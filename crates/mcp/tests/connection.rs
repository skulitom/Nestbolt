use rmcp::{ServiceExt, model::CallToolRequestParams, transport::TokioChildProcess};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{process::Command, time::timeout};

#[path = "../../core/tests/support/count.rs"]
mod count;
#[path = "../../core/tests/support/folder.rs"]
mod folder;
use folder::Folder;

fn args(value: Value) -> serde_json::Map<String, Value> {
    value.as_object().unwrap().clone()
}

/// The message of a refused call: a tool result marked as an error, never a
/// protocol error, so that clients show it to the model.
fn refusal<E: std::fmt::Debug>(reply: Result<rmcp::model::CallToolResult, E>) -> String {
    let reply = reply.unwrap();
    assert_eq!(reply.is_error, Some(true), "{reply:?}");
    reply.content[0].as_text().unwrap().text.clone()
}

#[tokio::test(flavor = "current_thread")]
async fn standalone_lightburn_open_lines_nest_and_export_over_stdio() {
    let workspace = Folder::new("mcp-open-lines");
    let source = include_str!("../../core/tests/fixtures/open-lines.lbrn2");
    std::fs::write(workspace.join("open-lines.lbrn2"), source).unwrap();
    timeout(Duration::from_secs(90), async {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"));
        command.env("NESTBOLT_WORKSPACE", &workspace);
        let client = ().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
        let call = |name: &'static str, value: Value| { let client = &client; async move {
            client.call_tool(CallToolRequestParams::new(name).with_arguments(args(value))).await
        }};
        let imported = call("import_parts", json!({"paths":["open-lines.lbrn2"]})).await.unwrap().structured_content.unwrap();
        assert_eq!(imported["part_count"], 4);
        let library = &imported["library_path"];
        let saved: Value = serde_json::from_slice(&std::fs::read(workspace.join(library.as_str().unwrap())).unwrap()).unwrap();
        assert_eq!(saved["lightburn"]["xml"], source);
        let request = json!({"sheets":[{"width_mm":100,"height_mm":80}],"spacing_mm":1,"edge_spacing_mm":1});
        let nested = call("nest", json!({"library_path":library,"request":request,"out_dir":"nested","time_budget_s":1})).await.unwrap().structured_content.unwrap();
        assert_eq!(nested["validation"]["valid"], true);
        assert_eq!(nested["validation"]["metrics"]["placed_parts"], 4);
        let checked = call("validate_layout", json!({"library_path":library,"request":request,"layout_path":"nested/layout.json"})).await.unwrap().structured_content.unwrap();
        assert_eq!(checked["valid"], true);
        // Issue #61: put placement 1 on top of placement 0, as a second copy of it.
        let mut stacked: Value = serde_json::from_slice(&std::fs::read(workspace.join("nested/layout.json")).unwrap()).unwrap();
        stacked["placements"][1] = stacked["placements"][0].clone();
        std::fs::write(workspace.join("stacked.json"), serde_json::to_vec(&stacked).unwrap()).unwrap();
        let invalid = call("validate_layout", json!({"library_path":library,"request":request,"layout_path":"stacked.json"})).await.unwrap().structured_content.unwrap();
        assert_eq!(invalid["valid"], false);
        let violations = invalid["violations"].as_array().unwrap();
        let named = |code: &str| violations.iter().filter(|v| v["code"] == code).map(|v| v.get("placements").cloned()).collect::<Vec<_>>();
        assert_eq!(named("copy"), [Some(json!([1]))]);
        assert_eq!(named("overlap"), [Some(json!([0, 1]))]);
        assert!(!named("quantity").is_empty() && named("quantity").iter().all(Option::is_none), "{violations:?}");
        let exported = call("export_layout", json!({"library_path":library,"request":request,"layout_path":"nested/layout.json","out_dir":"exported","format":"lbrn2"})).await.unwrap().structured_content.unwrap();
        let mut paths = 0;
        for file in exported["files"].as_array().unwrap() {
            let text = std::fs::read_to_string(workspace.join(file.as_str().unwrap())).unwrap();
            paths += text.matches("<PrimList>L0 1</PrimList>").count();
            assert!(!text.contains("LineClosed"));
            assert!(text.contains("<Notes Value=\"Keep these paths open\"/>"));
        }
        assert_eq!(paths, 4);
        client.cancel().await.unwrap();
    }).await.expect("open-line MCP session timed out");
}

#[tokio::test(flavor = "current_thread")]
async fn lightburn_repair_prerequisites_are_explicit_over_stdio() {
    let workspace = Folder::new("mcp-repair");
    timeout(Duration::from_secs(60), async {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"));
        command.env("NESTBOLT_WORKSPACE", &workspace);
        let client = ().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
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
            std::fs::write(workspace.join(name), source).unwrap();
            let error = refusal(
                client
                    .call_tool(
                        CallToolRequestParams::new("import_parts").with_arguments(args(
                            json!({"paths":[name], "library_path":"rejected.json"}),
                        )),
                    )
                    .await,
            );
            assert!(error.contains(message), "{error}");
            assert!(!workspace.join("rejected.json").exists());
            assert_eq!(
                std::fs::read_to_string(workspace.join(name)).unwrap(),
                source
            );
        }
        std::fs::write(
            workspace.join("supported.lbrn2"),
            include_str!("../../core/tests/fixtures/roundtrip.lbrn2"),
        )
        .unwrap();
        let imported = client
            .call_tool(
                CallToolRequestParams::new("import_parts")
                    .with_arguments(args(json!({"paths":["supported.lbrn2"]}))),
            )
            .await
            .unwrap()
            .structured_content
            .unwrap();
        assert!(imported["part_count"].as_u64().unwrap() > 0);
        client.cancel().await.unwrap();
    })
    .await
    .expect("repair prerequisite MCP session timed out");
}

#[tokio::test(flavor = "current_thread")]
async fn quick_start_request_nests_revalidates_and_exports_over_stdio() {
    let workspace = Folder::new("mcp-quick");
    std::fs::write(
        workspace.join("panel.svg"),
        include_str!("../../core/tests/fixtures/common-panels.svg"),
    )
    .unwrap();
    timeout(Duration::from_secs(90), async {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"));
        command.env("NESTBOLT_WORKSPACE", &workspace);
        let client = ().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
        let call = |name: &'static str, value: Value| { let client = &client; async move {
            client.call_tool(CallToolRequestParams::new(name).with_arguments(args(value))).await
        }};
        let imported = call("import_parts", json!({"paths":["panel.svg"]})).await.unwrap().structured_content.unwrap();
        let library = &imported["library_path"];
        let request = json!({"quick_start":true,"parts":[{"id":"panel-1","quantity":4}],
            "sheets":[{"width_mm":200,"height_mm":100,"count":1}],"spacing_mm":1,"edge_spacing_mm":1});
        let nested = call("nest", json!({"library_path":library,"request":request,"out_dir":"nested","time_budget_s":1})).await.unwrap().structured_content.unwrap();
        assert_eq!(nested["validation"]["valid"], true);
        assert_eq!(nested["validation"]["metrics"]["placed_parts"], 4);
        let checked = call("validate_layout", json!({"library_path":library,"request":request,"layout_path":"nested/layout.json"})).await.unwrap().structured_content.unwrap();
        assert_eq!(checked["valid"], true);
        let exported = call("export_layout", json!({"library_path":library,"request":request,"layout_path":"nested/layout.json","out_dir":"exported","format":"svg"})).await.unwrap().structured_content.unwrap();
        assert!(!exported["files"].as_array().unwrap().is_empty());
        for file in exported["files"].as_array().unwrap() {
            assert!(std::fs::read_to_string(workspace.join(file.as_str().unwrap())).unwrap().contains("<svg"));
        }
        client.cancel().await.unwrap();
    }).await.unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn lightburn_lead_sidecars_keep_the_editable_project_and_revalidate() {
    let workspace = Folder::new("mcp-lead-group");
    std::fs::write(
        workspace.join("lead-group.lbrn2"),
        include_str!("../../core/tests/fixtures/lead-group.lbrn2"),
    )
    .unwrap();
    timeout(Duration::from_secs(90),async {
        let mut command=Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"));command.env("NESTBOLT_WORKSPACE",&workspace);
        let client=().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
        let call=|name:&'static str,value:Value|{let client=&client;async move {
            client.call_tool(CallToolRequestParams::new(name).with_arguments(args(value))).await
        }};
        let imported=call("import_parts",json!({"paths":["lead-group.lbrn2"]})).await.unwrap().structured_content.unwrap();
        let library=&imported["library_path"];
        let request=json!({"parts":[{"id":"lead-group-unit-1","quantity":2}],"sheets":[{"width_mm":150,"height_mm":100}],
            "spacing_mm":0.2,"edge_spacing_mm":1,"lead_in":{"kerf_mm":0.2}});
        let nested=call("nest",json!({"library_path":library,"request":request,"out_dir":"nested","time_budget_s":1})).await.unwrap().structured_content.unwrap();
        assert_eq!(nested["validation"]["valid"],true);
        assert_eq!(nested["lead_in"]["expected_contours"],10);
        assert_eq!(nested["lead_in"]["reserved_contours"],8);
        assert_eq!(nested["lead_in"]["flagged_contours"],2);
        assert_eq!(nested["files"].as_array().unwrap().len(),3);
        let checked=call("validate_layout",json!({"library_path":library,"request":request,"layout_path":"nested/layout.json"})).await.unwrap().structured_content.unwrap();
        assert_eq!(nested["lead_in"],checked["lead_in"]);
        let exported=call("export_layout",json!({"library_path":library,"request":request,"layout_path":"nested/layout.json","out_dir":"exported"})).await.unwrap().structured_content.unwrap();
        for file in exported["files"].as_array().unwrap() {
            let name=file.as_str().unwrap();let text=std::fs::read_to_string(workspace.join(name)).unwrap();
            assert_eq!(text,std::fs::read_to_string(workspace.join("nested").join(std::path::Path::new(name).file_name().unwrap())).unwrap());
            if name.ends_with(".lbrn2") { assert!(text.contains("<leadIn Value=\"0\"/>")); assert!(!text.contains("LEADIN")); }
            else { assert!(name.contains("-cuts."));assert!(text.contains("LEADIN")); }
        }
        client.cancel().await.unwrap();
    }).await.unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn lead_allowances_report_flags_and_revalidate_identically() {
    let workspace = Folder::new("mcp-leads");
    std::fs::write(
        workspace.join("leads.svg"),
        include_str!("../../core/tests/fixtures/leads.svg"),
    )
    .unwrap();
    timeout(Duration::from_secs(90),async {
        let mut command=Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"));command.env("NESTBOLT_WORKSPACE",&workspace);
        let client=().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
        let call=|name:&'static str,value:Value|{let client=&client;async move {
            client.call_tool(CallToolRequestParams::new(name).with_arguments(args(value))).await
        }};
        let imported=call("import_parts",json!({"paths":["leads.svg"]})).await.unwrap().structured_content.unwrap();
        let library=&imported["library_path"];
        let request=json!({"parts":[{"id":"leads-1","quantity":2}],"sheets":[{"width_mm":60,"height_mm":35}],
            "spacing_mm":0.2,"edge_spacing_mm":1,"lead_in":{"kerf_mm":0.2}});
        let nested=call("nest",json!({"library_path":library,"request":request,"out_dir":"nested","time_budget_s":1})).await.unwrap().structured_content.unwrap();
        assert_eq!(nested["validation"]["valid"],true);
        assert_eq!(nested["lead_in"]["expected_contours"],6);assert_eq!(nested["lead_in"]["flagged_contours"],2);
        assert_eq!(nested["lead_in"]["validation"]["source_checked"],true);
        assert_eq!(nested["lead_in"]["validation"]["coverage"],json!({"expected_contours":6,"reserved_contours":4,"flagged_contours":2}));
        assert_eq!(nested["lead_in"]["options"]["length_mm"],3.0);
        let checked=call("validate_layout",json!({"library_path":library,"request":request,"layout_path":"nested/layout.json"})).await.unwrap().structured_content.unwrap();
        assert_eq!(nested["lead_in"],checked["lead_in"]);
        assert_eq!(nested["validation"]["metrics"],checked["metrics"]);
        let exported=call("export_layout",json!({"library_path":library,"request":request,"layout_path":"nested/layout.json","out_dir":"exported"})).await.unwrap().structured_content.unwrap();
        assert_eq!(nested["lead_in"],exported["lead_in"]);
        for file in exported["files"].as_array().unwrap() {
            let name=file.as_str().unwrap();let text=std::fs::read_to_string(workspace.join(name)).unwrap();
            assert!(text.contains("LEADIN"));
            assert_eq!(text,std::fs::read_to_string(workspace.join("nested").join(std::path::Path::new(name).file_name().unwrap())).unwrap());
        }
        let mut bad=request;bad["lead_in"]["length_mm"]=json!(0.4);
        assert!(refusal(call("nest",json!({"library_path":library,"request":bad,"out_dir":"bad","time_budget_s":1})).await).contains("between 0.5 and 50"));
        client.cancel().await.unwrap();
    }).await.unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn common_line_parameter_controls_spacing_and_export_report() {
    let workspace = Folder::new("mcp-common");
    std::fs::write(
        workspace.join("panel.svg"),
        include_str!("../../core/tests/fixtures/common-panels.svg"),
    )
    .unwrap();
    timeout(Duration::from_secs(90),async {
        let mut command=Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"));command.env("NESTBOLT_WORKSPACE",&workspace);
        let client=().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
        let call=|name:&'static str,value:Value|{let client=&client;async move {
            client.call_tool(CallToolRequestParams::new(name).with_arguments(args(value))).await
        }};
        let imported=call("import_parts",json!({"paths":["panel.svg"]})).await.unwrap().structured_content.unwrap();
        let library=&imported["library_path"];
        std::fs::write(workspace.join("parts.svg"), include_str!("../../../examples/parts.svg")).unwrap();
        let parts = call("import_parts", json!({"paths": ["parts.svg"]})).await.unwrap().structured_content.unwrap();
        let holes = json!({"parts": [{"id":"parts-1","quantity":1},{"id":"parts-2","quantity":2}],
            "sheets":[{"width_mm":90,"height_mm":70,"count":1}], "spacing_mm":1, "edge_spacing_mm":1,
            "common_line":{"kerf_mm":0.2,"search_bonus":true,"allow_part_in_hole":true}});
        let nested = call("nest", json!({"library_path":parts["library_path"],"request":holes,
            "out_dir":"with-inserts","time_budget_s":3})).await.unwrap().structured_content.unwrap();
        assert_eq!(nested["validation"]["valid"],true);
        assert_eq!(nested["parts_in_holes"],2);
        let exported = call("export_layout", json!({"library_path":parts["library_path"],"request":holes,
            "layout_path":"with-inserts/layout.json","out_dir":"insert-exports","format":"dxf"})).await.unwrap().structured_content.unwrap();
        assert_eq!(exported["common_line"],nested["common_line"]);
        for bonus in [false,true] {
        let request=json!({"parts":[{"id":"panel-1","quantity":2}],"sheets":[{"width_mm":86,"height_mm":36}],
            "spacing_mm":5,"edge_spacing_mm":1,"common_line":{"kerf_mm":0.2,"search_bonus":bonus}});
        let nested=call("nest",json!({"library_path":library,"request":request,"out_dir":format!("nested-{bonus}"),"time_budget_s":1})).await.unwrap().structured_content.unwrap();
        assert_eq!(nested["validation"]["valid"],true);assert_eq!(nested["parts_in_holes"],0);
        assert!((nested["common_line"][0]["saved_length_mm"].as_f64().unwrap()-30.0).abs()<0.01);
        let exported=call("export_layout",json!({"library_path":library,"request":request,"layout_path":format!("nested-{bonus}/layout.json"), "out_dir":format!("exported-{bonus}"),"format":"svg"})).await.unwrap().structured_content.unwrap();
        assert_eq!(nested["common_line"],exported["common_line"]);
        let svg=std::fs::read_to_string(workspace.join(exported["files"][0].as_str().unwrap())).unwrap();assert!(svg.contains("id=\"COMMON\""));
        let mut bad=request;bad["common_line"]["kerf_mm"]=json!(0.01);
        let error=refusal(call("nest",json!({"library_path":library,"request":bad,"out_dir":"bad","time_budget_s":1})).await);
        assert!(error.to_string().contains("at least 0.05"));
        }
        // Drawn tool paths omit kerf_mm. The two panels must touch to fit
        // despite the 5 mm ordinary spacing. Re-export from the saved layout.
        let request = json!({
            "parts":[{"id":"panel-1","quantity":2}],
            "sheets":[{"width_mm":86,"height_mm":36,"count":1}],
            "spacing_mm":5,"edge_spacing_mm":1,
            "common_line":{"tool_paths":true,"search_bonus":true}
        });
        let nested = call("nest", json!({
            "library_path":library,"request":request,"out_dir":"tool-paths","time_budget_s":2
        })).await.unwrap().structured_content.unwrap();
        assert_eq!(nested["validation"]["valid"], true);
        let report = &nested["common_line"][0];
        assert_eq!(report["kerf_mm"], 0.0);
        assert!((report["shared_length_mm"].as_f64().unwrap() - 30.0).abs() < 0.01);
        let exported = call("export_layout", json!({
            "library_path":library,"request":request,"layout_path":nested["layout_path"],
            "out_dir":"tool-path-export","format":"svg"
        })).await.unwrap().structured_content.unwrap();
        assert_eq!(exported["common_line"], nested["common_line"]);
        let svg = std::fs::read_to_string(workspace.join(exported["files"][0].as_str().unwrap())).unwrap();
        let cut = svg.split_once(r#"<g id="CUT""#).unwrap().1.split_once("</g>").unwrap().0;
        assert_eq!(cut.matches("<path").count(), 2);
        assert!(!cut.contains('Z'));
        assert!(svg.contains(r#"<g id="COMMON""#));
        let quoted = call("quote_layout", json!({
            "library_path":library,"request":request,"layout_path":nested["layout_path"]
        })).await.unwrap().structured_content.unwrap();
        assert_eq!(quoted["quote"]["total_pierces"], 3);
        assert_eq!(quoted["quote"]["total_pierces"], report["paths_with_common"]);

        // A line for the leftover, asked for only when the files are written.
        assert!(nested.get("offcut_lines").is_none() && exported.get("offcut_lines").is_none());
        let roomy = json!({"parts":[{"id":"panel-1","quantity":2}],"sheets":[{"width_mm":200,"height_mm":300}],
            "spacing_mm":2,"edge_spacing_mm":1});
        let nested = call("nest", json!({"library_path":library,"request":roomy,"out_dir":"roomy","time_budget_s":1}))
            .await.unwrap().structured_content.unwrap();
        let lined = call("export_layout", json!({"layout_path":nested["layout_path"],"out_dir":"roomy-export",
            "format":"svg","offcut_line":{"gap_mm":8}})).await.unwrap().structured_content.unwrap();
        assert_eq!(lined["offcut_lines"][0]["gap_mm"], 8.0);
        let svg = std::fs::read_to_string(workspace.join(lined["files"][0].as_str().unwrap())).unwrap();
        assert!(svg.contains(r#"<g id="OFFCUT""#));
        let left = call("export_offcut", json!({"layout_path":nested["layout_path"],"out_dir":"roomy-left",
            "offcut_line":{"gap_mm":8}})).await.unwrap().structured_content.unwrap();
        let piece = &lined["offcut_lines"][0]["pieces"][0];
        let area = |v: &Value| v["area_mm2"].as_f64().unwrap();
        assert!((area(&left["remnants"][0]) - area(piece)).abs() < 1.0, "{left}");

        // Cuts that break up the scrap: counted in the replies, listed only in report.json.
        assert!(nested.get("skeleton_cuts").is_none() && lined.get("skeleton_cuts").is_none());
        let mut broken = roomy.clone();
        broken["skeleton_cuts"] = json!({"pieces":3});
        let nested = call("nest", json!({"library_path":library,"request":broken,"out_dir":"broken","time_budget_s":1}))
            .await.unwrap().structured_content.unwrap();
        let sheet = &nested["skeleton_cuts"]["sheets"][0];
        assert!(sheet["count"].as_u64().unwrap() >= 2 && sheet.get("cuts_mm").is_none(), "{sheet}");
        let summary = nested["summary"].as_str().unwrap();
        assert!(summary.contains("into 3 pieces of up to 200 × 100 mm"), "{summary}");
        assert!(!summary.contains("offcut"), "{summary}");
        let exported = call("export_layout", json!({"layout_path":nested["layout_path"],"out_dir":"broken-export",
            "format":"svg","skeleton_cuts":{"pieces":2,"direction":"vertical","kerf_mm":1}}))
            .await.unwrap().structured_content.unwrap();
        let plan = &exported["skeleton_cuts"];
        assert_eq!((&plan["gap_mm"], &plan["kerf_range_mm"][1]), (&json!(0.75), &json!(1.5)));
        assert!(exported["note"].as_str().unwrap().contains("for a cut 1 mm wide"), "{exported}");
        let svg = std::fs::read_to_string(workspace.join(exported["files"][0].as_str().unwrap())).unwrap();
        assert!(svg.contains(r#"<g id="SKELETON""#));
        // Other pieces keep the width of cut that the nest was asked with.
        let mut wide = roomy.clone();
        wide["skeleton_cuts"] = json!({"kerf_mm":1.5});
        let wide = call("nest", json!({"library_path":library,"request":wide,"out_dir":"wide","time_budget_s":1}))
            .await.unwrap().structured_content.unwrap();
        let more = call("export_layout", json!({"layout_path":wide["layout_path"],"out_dir":"wide-export",
            "format":"svg","skeleton_cuts":{"pieces":6}})).await.unwrap().structured_content.unwrap();
        let more = &more["skeleton_cuts"];
        assert_eq!((&more["pieces"], &more["kerf_mm"]), (&json!(6), &json!(1.5)));
        let left = call("export_offcut", json!({"layout_path":nested["layout_path"],"out_dir":"broken-left"}))
            .await.unwrap().structured_content.unwrap();
        assert_eq!((&left["remnant_count"], &left["cut_up"]), (&json!(0), &json!(["sheet-0"])));
        client.cancel().await.unwrap();
    }).await.unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn lightburn_units_nest_and_export_without_losing_project_settings() {
    let workspace = Folder::new("mcp-lightburn");
    std::fs::write(
        workspace.join("roundtrip.lbrn2"),
        include_str!("../../core/tests/fixtures/roundtrip.lbrn2"),
    )
    .unwrap();
    timeout(Duration::from_secs(120),async {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"));
        command.env("NESTBOLT_WORKSPACE",&workspace);
        let client = ().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
        let call = |name:&'static str,value:Value| {
            let client = &client;
            async move {client.call_tool(CallToolRequestParams::new(name).with_arguments(args(value))).await}
        };
        let imported = call("import_parts",json!({"paths":["roundtrip.lbrn2"]})).await.unwrap().structured_content.unwrap();
        assert_eq!(imported["part_count"],3);
        assert_eq!(imported["lightburn"]["layers"][0]["kerf_mm"],0.2);
        assert!(imported["lightburn"].get("xml").is_none());
        let library = imported["library_path"].as_str().unwrap();
        let request = json!({"sheets":[{"width_mm":34,"height_mm":24}],"spacing_mm":1,"edge_spacing_mm":0.5});
        let estimate = call("estimate_sheets",json!({"library_path":library,"request":request})).await.unwrap().structured_content.unwrap();
        let expected:f64 = imported["parts"].as_array().unwrap().iter().map(|p|p["area_mm2"].as_f64().unwrap()).sum();
        // Import areas use the validator's 1e-6 mm grid; the estimator uses
        // unrounded bitmap corners. Their area difference is below 0.0001 mm².
        assert!((estimate["net_part_area_mm2"].as_f64().unwrap()-expected).abs()<1e-4);
        let nested = call("nest",json!({"library_path":library,"request":request,"out_dir":"nested","time_budget_s":1})).await.unwrap().structured_content.unwrap();
        assert_eq!(nested["validation"]["valid"],true);
        assert!(nested["files"].as_array().unwrap().len()>=2);
        for file in nested["files"].as_array().unwrap() {
            let file = file.as_str().unwrap();
            assert!(file.ends_with(".lbrn2"));
            let xml = std::fs::read_to_string(workspace.join(file)).unwrap();
            assert!(xml.contains("Original MIT rigid-unit integration fixture"));
            let doc = nestbolt_core::lightburn::Document::read(&xml,0.005).unwrap();
            assert!(doc.scene.shapes.iter().any(|s|s.fixed&&s.bounds_mm==Some([0.0,0.0,34.0,24.0])));
        }
        let exported = call("export_layout",json!({"library_path":library,"request":request,
            "layout_path":"nested/layout.json","out_dir":"without-outline","format":"lbrn2","sheet_outline":false})).await.unwrap().structured_content.unwrap();
        for file in exported["files"].as_array().unwrap() {
            let xml = std::fs::read_to_string(workspace.join(file.as_str().unwrap())).unwrap();
            let doc = nestbolt_core::lightburn::Document::read(&xml,0.005).unwrap();
            assert!(!doc.scene.shapes.iter().any(|s|s.fixed&&s.bounds_mm==Some([0.0,0.0,34.0,24.0])));
        }
        let lossy = refusal(call("export_layout",json!({"library_path":library,"request":request,
            "layout_path":"nested/layout.json","out_dir":"lossy","format":"svg"})).await);
        assert!(lossy.to_string().contains("retain its text"));
        std::fs::write(workspace.join("legacy.lbrn"), include_str!("../../core/tests/fixtures/legacy.lbrn")).unwrap();
        let legacy = call("import_parts",json!({"paths":["legacy.lbrn"]})).await.unwrap().structured_content.unwrap();
        assert_eq!(legacy["part_count"],1);
        let legacy_nested = call("nest",json!({"library_path":legacy["library_path"],
            "request":{"sheets":[{"width_mm":34,"height_mm":14}],"spacing_mm":1,"edge_spacing_mm":0.5},
            "out_dir":"legacy-nested","time_budget_s":1})).await.unwrap().structured_content.unwrap();
        assert_eq!(legacy_nested["validation"]["valid"],true);
        assert_eq!(legacy_nested["files"].as_array().unwrap().len(),1);
        let xml = std::fs::read_to_string(workspace.join(legacy_nested["files"][0].as_str().unwrap())).unwrap();
        assert_eq!(nestbolt_core::lightburn::Document::read(&xml,0.005).unwrap().scene.format_version,1);
        assert_eq!(xml.matches("<VertList>").count(),2);
        assert_eq!(xml.matches("<PrimList>").count(),2);
        assert!(xml.contains("Future=\"a &amp; b\""));
        client.cancel().await.unwrap();
    }).await.expect("LightBurn MCP session timed out");
}

#[tokio::test(flavor = "current_thread")]
async fn tools_import_nest_validate_export_and_estimate_inside_the_workspace() {
    let workspace = Folder::new("mcp");
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/parts.svg"),
        workspace.join("parts.svg"),
    )
    .unwrap();
    timeout(Duration::from_secs(120), async {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"));
        command.env("NESTBOLT_WORKSPACE", &workspace);
        let client = ().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
        let info = client.peer_info().unwrap();
        assert_eq!(info.server_info.as_ref().unwrap().name, "nestbolt");
        let mut names: Vec<_> = client
            .list_all_tools()
            .await
            .unwrap()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "estimate_sheets",
                "export_layout",
                "export_offcut",
                "import_parts",
                "nest",
                "quote_layout",
                "validate_layout"
            ]
        );

        let call = |name: &'static str, value: Value| {
            let client = &client;
            async move {
                client
                    .call_tool(CallToolRequestParams::new(name).with_arguments(args(value)))
                    .await
            }
        };
        std::fs::write(workspace.join("compact.svg"), include_str!("../../core/tests/fixtures/compact-points.svg")).unwrap();
        let frame = call("import_parts",json!({"paths":["compact.svg"]})).await.unwrap().structured_content.unwrap();
        assert_eq!(frame["part_count"], 1);
        assert_eq!(frame["parts"][0]["holes"], 1);
        assert!((frame["parts"][0]["area_mm2"].as_f64().unwrap() - 1000.0).abs() < 1e-9);
        std::fs::write(workspace.join("broken.svg"), include_str!("../../core/tests/fixtures/malformed-points.svg")).unwrap();
        let broken = refusal(call("import_parts",json!({"paths":["broken.svg"]})).await);
        assert!(broken.to_string().contains("Correct the coordinate pairs"));
        std::fs::write(workspace.join("gap.svg"),r#"<svg width="50mm" viewBox="0 0 50 50"><path id="outline" d="M0 0 H20 V20 H0 V0.2"/><rect x="30" width="10" height="10"/></svg>"#).unwrap();
        let open=refusal(call("import_parts",json!({"paths":["gap.svg"]})).await);
        assert!(open.contains("Close gaps up to 0.200000 mm"));
        assert!(open.contains("no partial library was created"));
        let repaired=call("import_parts",json!({"paths":["gap.svg"],"close_gaps_mm":0.2})).await.unwrap().structured_content.unwrap();
        assert_eq!(repaired["part_count"],2);
        assert_eq!(repaired["imports"][0]["report"]["closed_gaps"][0]["size_mm"],0.2);
        std::fs::write(workspace.join("layers.svg"),r##"<svg width="100mm" viewBox="0 0 100 100"><g id="CUT" stroke="black"><rect width="20" height="20"/></g><g id="SCORE" stroke="red"><rect x="40" width="10" height="10"/><text>label</text></g></svg>"##).unwrap();
        for (selection,expected_x) in [(json!({"paths":["layers.svg"],"layers":["SCORE"]}),40.0),
            (json!({"paths":["layers.svg"],"colors":["#000000"]}),0.0)] {
            let selected=call("import_parts",selection).await.unwrap().structured_content.unwrap();
            assert_eq!(selected["part_count"],1);
            assert_eq!(selected["parts"][0]["bounds_mm"][0],expected_x);
            assert_eq!(selected["imports"][0]["report"]["layers"].as_array().unwrap().len(),2);
        }
        std::fs::write(workspace.join("cleanup.svg"),r#"<svg width="100mm" viewBox="0 0 100 100"><path d="M0 0 H12 M8 0 H20 V20 H0 V0 M20 0 V20 M0 0 L0 0"/></svg>"#).unwrap();
        let cleaned=call("import_parts",json!({"paths":["cleanup.svg"]})).await.unwrap().structured_content.unwrap();
        assert_eq!(cleaned["part_count"],1);
        assert_eq!(cleaned["imports"][0]["report"]["cleanup"],json!({"duplicate_segments_removed":1,"zero_length_segments_removed":1,"overlapping_segments_merged":1}));
        std::fs::write(workspace.join("closed-retrace.svg"),include_str!("../../core/tests/fixtures/closed-retrace.svg")).unwrap();
        let retraced=call("import_parts",json!({"paths":["closed-retrace.svg"]})).await.unwrap().structured_content.unwrap();
        assert_eq!(retraced["parts"].as_array().unwrap().len(),1);
        assert_eq!(retraced["parts"][0]["holes"],1);
        assert_eq!(retraced["imports"][0]["report"]["cleanup"]["closed_path_overlaps_preserved"],2);
        let overlap = retraced["warnings"].as_array().unwrap().iter()
            .position(|w| w.as_str().unwrap().contains("keep closed paths connected"))
            .expect("retained overlap warning");
        // The reply is short: no coded copy of the warnings, and nothing empty.
        let report = &retraced["imports"][0]["report"];
        assert!(report.get("entries").is_none() && report.get("open_contours").is_none(), "{report}");
        let saved: Value = serde_json::from_slice(&std::fs::read(workspace.join(retraced["library_path"].as_str().unwrap())).unwrap()).unwrap();
        assert_eq!(saved["imports"][0]["report"]["entries"][overlap],
            json!({"kind":"overlaps_kept","sources":[{"layer":"0","entity":"path"},{"layer":"0","entity":"path"}]}));
        std::fs::write(workspace.join("viewport.svg"),include_str!("../../core/tests/fixtures/viewport.svg")).unwrap();
        std::fs::write(workspace.join("width.dxf"),include_str!("../../core/tests/fixtures/polyline-width.dxf")).unwrap();
        std::fs::write(workspace.join("inch-hole.svg"),include_str!("../../core/tests/fixtures/inch-hole.svg")).unwrap();
        let physical=call("import_parts",json!({"paths":["viewport.svg","width.dxf","inch-hole.svg"]})).await.unwrap().structured_content.unwrap();
        assert_eq!(physical["part_count"],3);
        assert_eq!(physical["parts"][2]["holes"],1);
        for (value,expected) in physical["parts"][0]["bounds_mm"].as_array().unwrap().iter().zip([65.4,-62.7,85.4,-42.7]) {
            assert!((value.as_f64().unwrap()-expected).abs()<1e-9);
        }
        assert_eq!(physical["parts"][1]["bounds_mm"],json!([0.0,0.0,10.0,5.0]));
        assert!(physical["warnings"].as_array().unwrap().iter().any(|w|w.as_str().unwrap().contains("polyline widths ignored")));
        let legacy="0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\nCUT_Ø\n70\n1\n90\n4\n10\n0\n20\n0\n10\n20\n20\n0\n10\n20\n20\n10\n10\n0\n20\n10\n0\nENDSEC\n0\nEOF\n";
        std::fs::write(workspace.join("arranged.svg"),include_str!("../../core/tests/fixtures/prearranged-sheet.svg").replace("id=\"SHEET\"","id=\"MATERIAL\"")).unwrap();
        let arranged=call("import_parts",json!({"paths":["arranged.svg"],"sheet_layers":["MATERIAL"]})).await.unwrap().structured_content.unwrap();
        assert_eq!(arranged["part_count"],2);
        assert_eq!(arranged["sheet_outlines"][0]["width_mm"],200.0);
        assert!(arranged["sheet_outlines"][0].get("outline_mm").is_none(),"heavy geometry stays in the library");
        let sheet_request=json!({"sheets":[{"from_import":"arranged-sheet-1","count":1}],"spacing_mm":1,"edge_spacing_mm":1});
        let on_sheet=call("nest",json!({"library_path":arranged["library_path"],"request":sheet_request,"time_budget_s":2,"out_dir":"sheet-run"})).await.unwrap().structured_content.unwrap();
        assert_eq!(on_sheet["validation"]["valid"],true);
        let checked_sheet=call("validate_layout",json!({"library_path":arranged["library_path"],"request":sheet_request,"layout_path":on_sheet["layout_path"]})).await.unwrap().structured_content.unwrap();
        assert_eq!(checked_sheet["valid"],true);
        let sheet_job:Value=serde_json::from_slice(&std::fs::read(workspace.join("sheet-run/job.json")).unwrap()).unwrap();
        assert_eq!(sheet_job["stocks"][0]["outline"][0]["holes"].as_array().unwrap().len(),1);
        std::fs::write(workspace.join("legacy.dxf"),legacy.chars().map(|c|c as u8).collect::<Vec<_>>()).unwrap();
        let decoded=call("import_parts",json!({"paths":["legacy.dxf"],"layers":["CUT_Ø"],"dxf_unit_mm":25.4})).await.unwrap().structured_content.unwrap();
        assert_eq!(decoded["part_count"],1);assert_eq!(decoded["parts"][0]["bounds_mm"][2],508.0);
        assert_eq!(decoded["imports"][0]["report"]["units"]["declared"],false);
        assert_eq!(decoded["imports"][0]["report"]["units"]["possible_inches"],true);
        let imported = call("import_parts", json!({"paths": ["parts.svg"]})).await.unwrap();
        let imported = imported.structured_content.unwrap();
        assert_eq!(imported["part_count"], 4);
        let library = imported["library_path"].as_str().unwrap().to_owned();
        let request = json!({
            "parts": [{"id": "parts-1", "quantity": 2}, {"id": "parts-2", "quantity": 6},
                      {"id": "parts-3", "quantity": 2}, {"id": "parts-4", "quantity": 3}],
            "sheets": [{"width_mm": 300, "height_mm": 200, "margins_mm": {"left": 3, "right": 3, "bottom": 3, "top": 3}}],
            "spacing_mm": 1.0, "edge_spacing_mm": 1.0
        });
        let mut layouts = vec![];
        let mut repeatable = true;
        for run in ["a", "b"] {
            let nested = call("nest", json!({"library_path": library, "request": request,
                "time_budget_s": 5, "seed": 3, "out_dir": format!("runs/{run}")}))
                .await
                .unwrap()
                .structured_content
                .unwrap();
            assert_eq!(nested["validation"]["valid"], true);
            assert!(nested["files"].as_array().unwrap().len() >= 2);
            // A slow (debug) build may reach the real-time limit first; that
            // run is reported as not repeatable and need not match.
            repeatable &= nested["repeatable"] == true;
            layouts.push(std::fs::read(workspace.join(nested["layout_path"].as_str().unwrap())).unwrap());
        }
        if repeatable && layouts[0] != layouts[1] {
            panic!("the same seed and budget gave different layouts");
        }
        let checked = call("validate_layout", json!({"library_path": library, "request": request,
            "layout_path": "runs/a/layout.json"})).await.unwrap().structured_content.unwrap();
        assert_eq!(checked["valid"], true);
        let exported = call("export_layout", json!({"library_path": library, "request": request,
            "layout_path": "runs/a/layout.json", "out_dir": "export", "sheet_outline": true}))
            .await.unwrap().structured_content.unwrap();
        assert!(exported["files"][0].as_str().unwrap().ends_with(".svg"));
        let svg = std::fs::read_to_string(workspace.join("export/sheet-0.svg")).unwrap();
        let dxf = std::fs::read_to_string(workspace.join("export/sheet-0.dxf")).unwrap();
        assert!(svg.contains(r##"<g id="CUT" fill="none" stroke="#000000""##));
        assert!(svg.contains(r##"<g id="SHEET" fill="none" stroke="#f36926""##));
        assert!(dxf.contains("2\nSHEET\n70\n0\n62\n30\n420\n15952166\n"));
        assert!(dxf.contains("\n8\nSHEET\n62\n256\n"));
        let estimate = call("estimate_sheets", json!({"library_path": library, "request": request}))
            .await.unwrap().structured_content.unwrap();
        assert!(estimate["sheets_lower_bound"].as_f64().unwrap() >= 1.0);
        // Paths outside the workspace are refused with an actionable message.
        let outside = refusal(call("import_parts", json!({"paths": ["../outside.svg"]})).await);
        assert!(outside.contains("workspace") || outside.contains(".."));
        client.cancel().await.unwrap();
    })
    .await
    .expect("MCP session timed out");
}

#[tokio::test(flavor = "current_thread")]
async fn lightburn_import_diagnostics_reach_mcp_and_saved_library() {
    let workspace = Folder::new("mcp-diagnostics");
    let source = include_str!("../../core/tests/fixtures/native-diagnostics.lbrn2");
    std::fs::write(workspace.join("native-diagnostics.lbrn2"), source).unwrap();
    timeout(Duration::from_secs(30), async {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"));
        command.env("NESTBOLT_WORKSPACE", &workspace);
        let client = ().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
        let imported = client
            .call_tool(
                CallToolRequestParams::new("import_parts")
                    .with_arguments(args(json!({"paths":["native-diagnostics.lbrn2"]}))),
            )
            .await
            .unwrap()
            .structured_content
            .unwrap();
        assert_eq!(imported["part_count"], 4);
        let saved: Value = serde_json::from_slice(
            &std::fs::read(workspace.join(imported["library_path"].as_str().unwrap())).unwrap(),
        )
        .unwrap();
        assert_eq!(saved["lightburn"]["xml"], source);
        assert_eq!(imported["warnings"], saved["warnings"]);
        let values: Vec<_> = imported["warnings"]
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
        let messages = imported["warnings"]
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
        client.cancel().await.unwrap();
    })
    .await
    .expect("diagnostic import timed out");
}

#[tokio::test(flavor = "current_thread")]
async fn export_offcut_and_quote_layout_work_end_to_end_over_stdio() {
    let workspace = Folder::new("mcp-shop");
    std::fs::write(
        workspace.join("panel.svg"),
        include_str!("../../core/tests/fixtures/common-panels.svg"),
    )
    .unwrap();
    timeout(Duration::from_secs(90), async {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"));
        command.env("NESTBOLT_WORKSPACE", &workspace);
        let client = ().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
        let call = |name: &'static str, value: Value| {
            let client = &client;
            async move {
                client
                    .call_tool(CallToolRequestParams::new(name).with_arguments(args(value)))
                    .await
            }
        };
        let imported = call("import_parts", json!({"paths": ["panel.svg"]}))
            .await
            .unwrap()
            .structured_content
            .unwrap();
        let library = &imported["library_path"];
        let request = json!({
            "name": "mcp-shop-quote",
            "parts": [{"id": "panel-1", "quantity": 2}],
            "sheets": [{"width_mm": 400, "height_mm": 300, "margins_mm": {"left": 5, "right": 5, "bottom": 5, "top": 5}}],
            "spacing_mm": 1.0,
            "edge_spacing_mm": 1.0
        });
        let nested = call(
            "nest",
            json!({"library_path": library, "request": request, "out_dir": "nested", "time_budget_s": 1, "time_limit_s": 30}),
        )
        .await
        .unwrap()
        .structured_content
        .unwrap();
        assert_eq!(nested["validation"]["valid"], true);

        let quoted = call(
            "quote_layout",
            json!({
                "library_path": library,
                "request": request,
                "layout_path": "nested/layout.json",
                "pricing": {
                    "sheet_cost": 30.0,
                    "credit_offcut": true,
                    "cut_speed_mm_per_min": 1500.0,
                    "pierce_seconds": 1.0,
                    "machine_rate_per_hour": 60.0,
                    "setup_cost": 5.0,
                    "currency": "USD"
                }
            }),
        )
        .await
        .unwrap()
        .structured_content
        .unwrap();
        assert_eq!(quoted["quote"]["placed_parts"], 2);
        assert!(quoted["quote"]["net_cut_length_mm"].as_f64().unwrap() > 100.0);
        assert!(quoted["quote"]["costs"]["total_cost"].as_f64().unwrap() > 5.0);
        assert!(quoted["markdown"].as_str().unwrap().contains("# Nestbolt Job Quote"));
        assert!(quoted.get("note").is_none());
        // A price for a stock that the order does not have is in no total, and the reply says so.
        let oak = call("quote_layout", json!({"layout_path": "nested", "pricing": {"sheet_cost": 20, "stock_costs": {"oak": 60}}}))
            .await.unwrap().structured_content.unwrap();
        assert_eq!(oak["quote"]["warnings"], json!(["stock_costs has a price for oak, but this order has no such sheet. Its sheets: sheet-type-1."]));
        let no_speed = call("quote_layout", json!({"layout_path": "nested", "pricing": {"sheet_cost": 20, "machine_rate_per_hour": 60}}))
            .await.unwrap().structured_content.unwrap();
        let words = "The cut length is not in the time or the cost. Give the cutting speed to count it.";
        assert_eq!(no_speed["quote"]["warnings"], json!([words]));
        assert_eq!(no_speed["markdown"].as_str().unwrap().matches(words).count(), 1);
        assert!(no_speed.get("note").is_none());
        // Nothing changed since the layout itself.
        let same = call("quote_layout", json!({"layout_path": "nested", "since_layout_path": "nested",
            "pricing": {"sheet_cost": 20, "passes": 2}})).await.unwrap().structured_content.unwrap();
        assert_eq!(same["quote"]["change"]["sheets"], 0);
        assert_eq!(same["quote"]["change"]["total_cost"], 0.0);
        // A free leftover, listed first, does not make the earlier full sheet free.
        let mut leftover = request.clone();
        leftover["sheets"] = json!([{"width_mm": 390, "height_mm": 300, "count": 1, "use_first": true}, request["sheets"][0]]);
        call("nest", json!({"library_path": library, "request": leftover, "out_dir": "leftover", "time_budget_s": 1, "time_limit_s": 30}))
            .await.unwrap();
        let saved = call("quote_layout", json!({"layout_path": "leftover", "since_layout_path": "nested",
            "pricing": {"stock_costs": {"sheet-type-1": 0, "sheet-type-2": 60}}})).await.unwrap().structured_content.unwrap();
        assert_eq!(saved["quote"]["change"]["material_cost"], -60.0);
        let back = json!({"layout_path": "nested", "since_layout_path": "leftover", "pricing": {"stock_costs": {"sheet-type-1": 60}},
            "since_stock_costs": {"sheet-type-1": 5}});
        let saved = call("quote_layout", back).await.unwrap().structured_content.unwrap();
        assert_eq!(saved["quote"]["change"]["material_cost"], 55.0);

        let offcut = call(
            "export_offcut",
            json!({
                "library_path": library,
                "request": request,
                "layout_path": "nested/layout.json",
                "out_dir": "offcuts",
                "mode": "exact"
            }),
        )
        .await
        .unwrap()
        .structured_content
        .unwrap();
        assert!(offcut["remnant_count"].as_u64().unwrap() >= 1);
        let svg_file = offcut["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f.as_str().unwrap().ends_with(".svg"))
            .unwrap()
            .as_str()
            .unwrap();
        assert!(
            std::fs::read_to_string(workspace.join(svg_file))
                .unwrap()
                .contains(r#"id="SHEET""#)
        );
        client.cancel().await.unwrap();
    })
    .await
    .expect("MCP offcut/quote test timed out");
}

#[tokio::test(flavor = "current_thread")]
async fn placement_anchor_nests_revalidates_and_exports_over_stdio() {
    let workspace = Folder::new("mcp-anchor");
    std::fs::write(
        workspace.join("panel.svg"),
        include_str!("../../core/tests/fixtures/common-panels.svg"),
    )
    .unwrap();
    timeout(Duration::from_secs(90), async {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"));
        command.env("NESTBOLT_WORKSPACE",&workspace);
        let client = ().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
        let call = |name: &'static str, value: Value| {
            let client = &client;
            async move { client.call_tool(CallToolRequestParams::new(name).with_arguments(args(value))).await }
        };
        let imported = call("import_parts",json!({"paths":["panel.svg"]})).await.unwrap().structured_content.unwrap();
        let library = &imported["library_path"];
        let mut request = json!({"placement_anchor":"bottom-left","sheets":[{"width_mm":120,"height_mm":90}]});
        let nested = call("nest",json!({"library_path":library,"request":request,"out_dir":"nested","time_budget_s":1,"time_limit_s":15})).await.unwrap().structured_content.unwrap();
        assert_eq!(nested["validation"]["valid"],true);
        let disk: Value = serde_json::from_slice(&std::fs::read(workspace.join("nested/report.json")).unwrap()).unwrap();
        let layout: Value = serde_json::from_slice(&std::fs::read(workspace.join("nested/layout.json")).unwrap()).unwrap();
        assert_eq!(nested["placement_anchor"].as_array().unwrap().len(),1);
        assert_eq!(nested["placement_anchor"][0]["sheet_id"],layout["sheets"][0]["id"]);
        assert_eq!(nested["placement_anchor"],disk["placement_anchor"]);
        let checked = call("validate_layout",json!({"library_path":library,"request":request,"layout_path":"nested/layout.json"})).await.unwrap().structured_content.unwrap();
        assert_eq!(checked["valid"],true);
        let exported = call("export_layout",json!({"library_path":library,"request":request,"layout_path":"nested/layout.json","out_dir":"exported","format":"svg"})).await.unwrap().structured_content.unwrap();
        let files = exported["files"].as_array().unwrap();
        assert_eq!(files.len(),1);
        assert!(std::fs::read_to_string(workspace.join(files[0].as_str().unwrap())).unwrap().contains("<svg"));
        request["placement_anchor"] = json!("bottom_left");
        let rejected = call("nest",json!({"library_path":library,"request":request,"out_dir":"bad","time_budget_s":1})).await.unwrap();
        assert_eq!(rejected.is_error, Some(true));
        let error = &rejected.content[0].as_text().unwrap().text;
        assert!(error.contains("unknown variant") && error.contains("bottom_left"),"{error}");
        client.cancel().await.unwrap();
    }).await.expect("anchor MCP session timed out");
}

#[tokio::test(flavor = "current_thread")]
async fn kept_placements_stay_while_more_parts_are_nested_over_stdio() {
    let workspace = Folder::new("mcp-keep");
    std::fs::write(
        workspace.join("panel.svg"),
        include_str!("../../core/tests/fixtures/common-panels.svg"),
    )
    .unwrap();
    timeout(Duration::from_secs(120), async {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"));
        command.env("NESTBOLT_WORKSPACE", &workspace);
        let client = ().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
        let call = |name: &'static str, value: Value| { let client = &client; async move {
            client.call_tool(CallToolRequestParams::new(name).with_arguments(args(value))).await
        }};
        let read = |path: &str| -> Value { serde_json::from_slice(&std::fs::read(workspace.join(path)).unwrap()).unwrap() };
        // Reading a coordinate from JSON can change its last binary digit.
        let stays = |kept: &Value, layout: &Value| {
            let found = layout["placements"].as_array().unwrap().iter()
                .find(|p| p["part_id"] == kept["part_id"] && p["copy_index"] == kept["copy_index"]).expect("kept placement is missing");
            assert_eq!(found["sheet_id"], kept["sheet_id"]);
            assert_eq!(found["transform"]["mirrored"], kept["transform"]["mirrored"]);
            for (a, b) in [(&found["transform"]["translation"][0], &kept["transform"]["translation"][0]),
                (&found["transform"]["translation"][1], &kept["transform"]["translation"][1]),
                (&found["transform"]["rotation_radians"], &kept["transform"]["rotation_radians"])] {
                assert!((a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-9, "{kept} moved");
            }
        };
        let imported = call("import_parts", json!({"paths":["panel.svg"]})).await.unwrap().structured_content.unwrap();
        let library = &imported["library_path"];
        let request = |quantity: u32| json!({"parts":[{"id":"panel-1","quantity":quantity}],
            "sheets":[{"width_mm":200,"height_mm":100}],"spacing_mm":1,"edge_spacing_mm":1});
        let first = call("nest", json!({"library_path":library,"request":request(2),"out_dir":"first","time_budget_s":1})).await.unwrap().structured_content.unwrap();
        assert_eq!(first["validation"]["metrics"]["placed_parts"], 2);
        let kept = read("first/layout.json");

        // Add to the layout: the first two placements stay where they are.
        let more = call("nest", json!({"library_path":library,"request":request(6),"out_dir":"more","time_budget_s":1,
            "keep_layout_path":"first/layout.json"})).await.unwrap().structured_content.unwrap();
        assert_eq!(more["validation"]["valid"], true);
        assert_eq!(more["validation"]["metrics"]["placed_parts"], 6);
        let layout = read("more/layout.json");
        for placement in kept["placements"].as_array().unwrap() {
            stays(placement, &layout);
        }
        let checked = call("validate_layout", json!({"library_path":library,"request":request(6),"layout_path":"more/layout.json"})).await.unwrap().structured_content.unwrap();
        assert_eq!(checked["valid"], true);

        // Keep one chosen placement through the request itself.
        let mut one = kept.clone();
        one["placements"].as_array_mut().unwrap().truncate(1);
        let mut locked = request(4);
        locked["keep"] = one.clone();
        let again = call("nest", json!({"library_path":library,"request":locked,"out_dir":"locked","time_budget_s":1})).await.unwrap().structured_content.unwrap();
        assert_eq!(again["validation"]["metrics"]["placed_parts"], 4);
        stays(&one["placements"][0], &read("locked/layout.json"));

        // The first sheet has room for a third panel, so plain keeping uses it. Once the
        // sheet is cut it stays as it is, and only the new sheet gets files.
        let on_first = |path: &str| read(path)["placements"].as_array().unwrap().iter()
            .filter(|p| p["sheet_id"] == "sheet-0").count();
        assert!(on_first("more/layout.json") > 2);
        let cut = call("nest", json!({"library_path":library,"request":request(6),"out_dir":"cut","time_budget_s":1,
            "keep_layout_path":"first/layout.json","cut_sheets":["sheet-0"]})).await.unwrap().structured_content.unwrap();
        assert_eq!(cut["validation"]["metrics"]["placed_parts"], 6);
        assert_eq!(on_first("cut/layout.json"), 2);
        assert!(cut["summary"].as_str().unwrap().contains("Already cut, so unchanged and without new cut files: sheet-0."), "{cut}");
        assert!(cut["summary"].as_str().unwrap().contains("Earlier cut files of the other sheets are out of date"), "{cut}");
        assert!(cut["files_note"].as_str().unwrap().contains("layer CUT"), "{cut}");
        let edges = call("nest", json!({"library_path":library,"request":request(1),"out_dir":"edges","time_budget_s":1,"sheet_outline":true})).await.unwrap().structured_content.unwrap();
        assert!(!edges["files_note"].as_str().unwrap().contains("bounding box"), "{edges}");
        // The quote says what is left of the work.
        let quote = |path: &str| call("quote_layout", json!({"layout_path":path}));
        let left = quote("cut/layout.json").await.unwrap().structured_content.unwrap();
        let sheets = left["quote"]["sheets"].as_array().unwrap();
        assert_eq!((&sheets[0]["already_cut"], sheets.len()), (&json!(true), 2), "{left}");
        assert_eq!(left["quote"]["to_cut"]["net_cut_length_mm"], sheets[1]["net_cut_length_mm"], "{left}");
        assert!(left["markdown"].as_str().unwrap().contains("**Still to cut:** 1 sheet, "), "{left}");
        let whole = quote("more/layout.json").await.unwrap().structured_content.unwrap();
        assert!(whole["quote"]["to_cut"].is_null() && !whole["markdown"].as_str().unwrap().contains("ut:** 1 sheet"), "{whole}");
        assert!(!workspace.join("cut/sheet-0.dxf").exists() && workspace.join("cut/sheet-1.dxf").exists());
        let alone = refusal(call("nest", json!({"library_path":library,"request":request(6),"out_dir":"alone","cut_sheets":["sheet-0"]})).await);
        assert!(alone.contains("cut_sheets needs keep_layout_path"), "{alone}");

        // The leftover's own outline is a sheet, so leaving `parts` out does not nest it.
        let left = call("export_offcut", json!({"layout_path":"cut/layout.json","out_dir":"left","sheet_id":"sheet-1"})).await.unwrap().structured_content.unwrap();
        let drawing = left["files"].as_array().unwrap().iter().find(|f| f.as_str().unwrap().ends_with(".dxf")).unwrap();
        let next = call("import_parts", json!({"paths":["panel.svg", drawing],"library_path":"new/folder/next.json"})).await.unwrap().structured_content.unwrap();
        assert!(next["parts"][0]["same_as_sheet_outline"].is_null(), "{next}");
        assert_eq!(next["parts"][1]["same_as_sheet_outline"], next["sheet_outlines"][0]["id"], "{next}");
        let every = call("nest", json!({"library_path":"new/folder/next.json","out_dir":"every","time_budget_s":1,
            "request":{"sheets":[{"width_mm":400,"height_mm":400}]}})).await.unwrap().structured_content.unwrap();
        assert_eq!(every["validation"]["metrics"]["placed_parts"], 1, "{every}");
        let again = refusal(call("import_parts", json!({"paths":["panel.svg"],"library_path":"new/folder/next.json"})).await);
        assert!(again.contains("already exists"), "{again}");

        // Both sources at once, or kept parts that overlap, are refused with the reason.
        let both = refusal(call("nest", json!({"library_path":library,"request":locked,"out_dir":"both","time_budget_s":1,
            "keep_layout_path":"first/layout.json"})).await);
        assert!(both.to_string().contains("use one"), "{both}");
        let mut stacked = kept.clone();
        stacked["placements"][1]["transform"] = stacked["placements"][0]["transform"].clone();
        let mut invalid = request(4);
        invalid["keep"] = stacked;
        let refused = refusal(call("nest", json!({"library_path":library,"request":invalid,"out_dir":"stacked","time_budget_s":1})).await);
        assert!(refused.to_string().contains("keep is not a valid layout for this request"), "{refused}");
        assert!(!workspace.join("stacked/layout.json").exists());
        client.cancel().await.unwrap();
    }).await.expect("keep MCP session timed out");
}

/// What a model meets first: a small tool list, forgiving input, refusals that
/// say what to change, and follow-up calls that need only the layout's path.
#[tokio::test(flavor = "current_thread")]
async fn an_agent_needs_few_words_for_an_ordinary_job() {
    let workspace = Folder::new("mcp-first-use");
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/parts.svg"),
        workspace.join("parts.svg"),
    )
    .unwrap();
    timeout(Duration::from_secs(120), async {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"));
        command.env("NESTBOLT_WORKSPACE", &workspace);
        let client = ().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
        // Every tool's schema goes into the model's context: it was 64 KB in v0.4.0.
        let tools = client.list_all_tools().await.unwrap();
        let size = serde_json::to_string(&tools).unwrap().len();
        assert!(size < 18_700, "the tool list is {size} bytes");
        for tool in &tools {
            let hints = tool.annotations.as_ref().unwrap();
            assert_eq!(hints.open_world_hint, Some(false), "{}", tool.name);
            assert_ne!(hints.destructive_hint, Some(true), "{}", tool.name);
        }
        let call = |name: &'static str, value: Value| {
            let client = &client;
            async move {
                client
                    .call_tool(CallToolRequestParams::new(name).with_arguments(args(value)))
                    .await
            }
        };
        let missing = refusal(call("import_parts", json!({"paths": ["part.svg"]})).await);
        assert!(missing.contains("the workspace folder has parts.svg"), "{missing}");
        let imported = call("import_parts", json!({"paths": ["parts.svg"]})).await.unwrap().structured_content.unwrap();
        assert_eq!((&imported["parts"][0]["width_mm"], &imported["parts"][0]["height_mm"]), (&json!(80.0), &json!(60.0)));
        let library = &imported["library_path"];
        let nest = |request: Value| call("nest", json!({"library_path": library, "request": request, "time_budget_s": 1, "time_limit_s": 30, "show_layout": true}));

        let unknown = refusal(nest(json!({"parts": [{"id": "frame"}], "sheets": [{"width_mm": 600, "height_mm": 400}]})).await);
        assert!(unknown.contains("parts-1 (frame)"), "{unknown}");
        let full = refusal(nest(json!({"parts": [{"id": "parts-1", "quantity": 200}], "sheets": [{"width_mm": 600, "height_mm": 400, "count": 1}]})).await);
        assert!(full.contains("At least 2 sheets") && full.contains("more time will not help"), "{full}");
        let large = refusal(nest(json!({"parts": [{"id": "parts-1"}], "sheets": [{"width_mm": 60, "height_mm": 40}]})).await);
        assert!(large.contains("parts-1 is 80.0 × 60.0 mm; the largest sheet has 60.0 × 40.0 mm"), "{large}");
        // A refused or failed nest leaves no empty run folder behind.
        assert_eq!(std::fs::read_dir(workspace.join("nestbolt/runs")).unwrap().count(), 0);

        let reply = nest(json!({"parts": [{"id": "parts-1", "quantity": 4, "rotations": [0, 180]}, {"id": "parts-2", "quantity": 6}],
            "sheets": [{"width_mm": 600, "height_mm": 400, "margins_mm": 5}], "spacing_mm": 2})).await.unwrap();
        let picture = reply.content.last().unwrap().as_image().unwrap();
        assert_eq!(picture.mime_type, "image/png");
        let nested = reply.structured_content.unwrap();
        let summary = nested["summary"].as_str().unwrap();
        assert!(summary.starts_with("All 10 parts are on 1 sheet of 600 × 400 mm. The parts cover 4.9% of the whole sheet area"), "{summary}");
        assert_eq!(nested["sheets"][0]["parts"], json!({"parts-1": 4, "parts-2": 6}));
        // One name for a sheet, that of its files and of the picture: its place in the list changes once another is cut.
        assert_eq!(nested["sheets"][0]["id"], "sheet-0");
        assert!(nested["sheets"][0]["number"].is_null(), "{nested}");
        // The two parts of the drawing that the request does not name are not lost without a word.
        assert_eq!(nested["left_out"], json!(["parts-3", "parts-4"]));
        assert!(summary.contains("LEFT OUT, since no copies were asked for: parts-3 (parts.svg), parts-4 (parts.svg)."), "{summary}");
        let png = std::fs::read(workspace.join(nested["preview_path"].as_str().unwrap())).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

        // The layout, or its folder, is enough for every later step.
        let layout = &nested["layout_path"];
        let checked = call("validate_layout", json!({"layout_path": layout})).await.unwrap().structured_content.unwrap();
        assert_eq!(checked["metrics"], nested["validation"]["metrics"]);
        let quoted = call("quote_layout", json!({"layout_path": nested["out_dir"], "pricing": {"cut_speed_mm_per_min": 1200}})).await.unwrap().structured_content.unwrap();
        assert_eq!(quoted["quote"]["placed_parts"], 10);
        let offcut = call("export_offcut", json!({"layout_path": layout, "out_dir": "offcut"})).await.unwrap().structured_content.unwrap();
        assert_eq!(offcut["remnant_count"], 1);
        let exported = call("export_layout", json!({"layout_path": layout, "out_dir": "again", "format": "svg"})).await.unwrap().structured_content.unwrap();
        assert_eq!(
            std::fs::read(workspace.join(exported["files"][0].as_str().unwrap())).unwrap(),
            std::fs::read(workspace.join(nested["files"][0].as_str().unwrap())).unwrap()
        );
        // A layout from elsewhere has to say what it was made from.
        std::fs::copy(workspace.join(layout.as_str().unwrap()), workspace.join("moved.json")).unwrap();
        let alone = refusal(call("validate_layout", json!({"layout_path": "moved.json"})).await);
        assert!(alone.contains("give library_path and request"), "{alone}");
        client.cancel().await.unwrap();
    })
    .await
    .expect("MCP session timed out");
}

/// A crossing outline is in no library, so the reply of `nest` is the last place to name it.
#[tokio::test(flavor = "current_thread")]
async fn a_part_skipped_at_import_is_named_in_the_reply_of_nest() {
    let workspace = Folder::new("mcp-skipped");
    // A frame with a window, a plate, and two outlines that cross themselves.
    let panel = r##"<svg xmlns="http://www.w3.org/2000/svg" width="300mm" height="200mm" viewBox="0 0 300 200"><g fill="none" stroke="#000"><rect width="80" height="60"/><rect x="10" y="10" width="60" height="40"/><rect x="100" width="50" height="30"/><path d="M160 0L200 30V0L160 30Z"/><path d="M210 0L250 30V0L210 30Z"/></g><use href="#clip"/></svg>"##;
    let tray = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100"><rect width="45" height="25" fill="none" stroke="#000"/></svg>"##;
    std::fs::write(workspace.join("panel #1.svg"), panel).unwrap();
    std::fs::write(workspace.join("tray.svg"), tray).unwrap();
    timeout(Duration::from_secs(90), async {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"));
        command.env("NESTBOLT_WORKSPACE", &workspace);
        let client = ().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
        let call = |name: &'static str, value: Value| {
            let client = &client;
            async move {
                let request = CallToolRequestParams::new(name).with_arguments(args(value));
                let reply = client.call_tool(request).await.unwrap();
                assert_ne!(reply.is_error, Some(true), "{:?}", reply.content);
                reply.structured_content.unwrap()
            }
        };
        let imported = call("import_parts", json!({"paths": ["panel #1.svg", "tray.svg"]})).await;
        let library_path = imported["library_path"].as_str().unwrap();
        let text = std::fs::read_to_string(workspace.join(library_path)).unwrap();
        let library = serde_json::from_str(&text).unwrap();
        // Several sheets, and every sheet's files; then a request that leaves a part out as well.
        for parts in [
            json!([{"id": "panel #1-1", "quantity": 5}, {"id": "panel #1-2", "quantity": 4}, {"id": "tray-1", "quantity": 3}]),
            json!([{"id": "panel #1-1", "quantity": 1}]),
        ] {
            let request = json!({"parts": parts, "sheets": [{"width_mm": 170, "height_mm": 130, "margins_mm": 5}], "spacing_mm": 1});
            let reply = call("nest", json!({"library_path": library_path, "request": request, "time_budget_s": 1, "time_limit_s": 30})).await;
            let folder = workspace.join(reply["out_dir"].as_str().unwrap());
            let summary = reply["summary"].as_str().unwrap();
            // As the server read it, with the margins of every side.
            let run = std::fs::read_to_string(folder.join("run.json")).unwrap();
            let run: Value = serde_json::from_str(&run).unwrap();
            let request = serde_json::from_value(run["request"].clone()).unwrap();
            count::expect_counted(&folder, &library, &request, 5, summary);
            let skipped = json!([{"file": "panel #1.svg", "parts": 2}]);
            let report = std::fs::read_to_string(folder.join("report.json")).unwrap();
            let report: Value = serde_json::from_str(&report).unwrap();
            assert_eq!((&reply["skipped_at_import"], &report["skipped_at_import"]), (&skipped, &skipped));
            assert!(summary.contains("NOT IN THIS LAYOUT: 2 parts of panel #1.svg, skipped at import"), "{summary}");
            // Nor is a symbol that the drawing uses and does not define.
            let undefined = json!([{"file": "panel #1.svg", "names": ["#clip"]}]);
            assert_eq!((&reply["undefined_blocks"], &report["undefined_blocks"]), (&undefined, &undefined));
            assert!(summary.contains("CHECK FOR MISSING PARTS") && summary.contains("\"#clip\" in panel #1.svg."), "{summary}");
        }
        client.cancel().await.unwrap();
    })
    .await
    .expect("MCP session timed out");
}

#[test]
fn version_and_help_answer_without_a_client() {
    let run = |arg: &str| {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"))
            .arg(arg)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(out.status.success(), "{arg}: {out:?}");
        assert!(out.stderr.is_empty(), "{arg}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let version = concat!("nestbolt-mcp ", env!("CARGO_PKG_VERSION"));
    for arg in ["--version", "-V"] {
        assert_eq!(run(arg).trim_end(), version);
    }
    for arg in ["--help", "-h"] {
        assert!(run(arg).contains("NESTBOLT_WORKSPACE"));
    }
}

/// Read as lines, as a client sees them: what `nest` tells while it works.
#[test]
fn nest_tells_that_it_checks_the_leads_and_its_progress_never_goes_back() {
    use std::io::{BufRead, BufReader, Write};
    let workspace = Folder::new("mcp-leads-progress");
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="30mm" viewBox="0 0 40 30"><path d="M0 0H40V30H0Z"/><circle cx="20" cy="15" r="6"/></svg>"#;
    std::fs::write(workspace.join("plate.svg"), svg).unwrap();
    let mut server = std::process::Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"))
        .env("NESTBOLT_WORKSPACE", &*workspace)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut to = server.stdin.take().unwrap();
    let mut lines = BufReader::new(server.stdout.take().unwrap()).lines();
    let mut ask = |id: u32, method: &str, params: Value| -> (Value, Vec<Value>) {
        let call = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        writeln!(to, "{call}").unwrap();
        if method == "initialize" {
            let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
            writeln!(to, "{ready}").unwrap();
        }
        let mut told = vec![];
        for line in lines.by_ref() {
            let line: Value = serde_json::from_str(&line.unwrap()).unwrap();
            if line["id"] == id {
                return (line["result"].clone(), told);
            }
            if line["method"] == "notifications/progress" {
                told.push(line["params"].clone());
            }
        }
        panic!("no answer to {method}");
    };
    ask(
        1,
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}),
    );
    let import = json!({"name": "import_parts", "arguments": {"paths": ["plate.svg"]}});
    let library = ask(2, "tools/call", import).0["structuredContent"]["library_path"].clone();
    for (id, leads) in [(3, true), (4, false)] {
        let mut request = json!({"sheets": [{"width_mm": 200, "height_mm": 100}], "spacing_mm": 1});
        if leads {
            request["lead_in"] = json!({"kerf_mm": 0.2});
        }
        let nest = json!({"name": "nest", "_meta": {"progressToken": "p"}, "arguments": {
            "library_path": library, "request": request, "out_dir": format!("nested-{id}"),
            "time_budget_s": 1, "time_limit_s": 30}});
        let (reply, told) = ask(id, "tools/call", nest);
        assert_eq!(
            reply["structuredContent"]["validation"]["valid"], true,
            "{reply}"
        );
        let at: Vec<f64> = told
            .iter()
            .map(|p| p["progress"].as_f64().unwrap())
            .collect();
        assert!(at.is_sorted(), "{told:?}");
        let checks = |p: &Value| p["message"] == "checking the leads";
        assert_eq!(
            told.iter().filter(|p| checks(p)).count(),
            usize::from(leads)
        );
        if leads {
            let last = told.last().unwrap();
            assert!(
                checks(last) && last["progress"] == last["total"],
                "{told:?}"
            );
        }
    }
    server.kill().unwrap();
    server.wait().unwrap();
}
