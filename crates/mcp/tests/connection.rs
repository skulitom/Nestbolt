use rmcp::{ServiceExt, model::CallToolRequestParams, transport::TokioChildProcess};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{process::Command, time::timeout};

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
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace = std::env::temp_dir().join(format!(
        "nestbolt-mcp-open-lines-{}-{stamp}",
        std::process::id()
    ));
    std::fs::create_dir_all(&workspace).unwrap();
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
        let nested = call("nest", json!({"library_path":library,"request":request,"out_dir":"nested","time_budget_s":1,"time_limit_s":60})).await.unwrap().structured_content.unwrap();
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
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace = std::env::temp_dir().join(format!(
        "nestbolt-mcp-repair-{}-{stamp}",
        std::process::id()
    ));
    std::fs::create_dir_all(&workspace).unwrap();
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
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace =
        std::env::temp_dir().join(format!("nestbolt-mcp-quick-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&workspace).unwrap();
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
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace = std::env::temp_dir().join(format!(
        "nestbolt-mcp-lead-group-{}-{stamp}",
        std::process::id()
    ));
    std::fs::create_dir_all(&workspace).unwrap();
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
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace =
        std::env::temp_dir().join(format!("nestbolt-mcp-leads-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&workspace).unwrap();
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
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace = std::env::temp_dir().join(format!(
        "nestbolt-mcp-common-{}-{stamp}",
        std::process::id()
    ));
    std::fs::create_dir_all(&workspace).unwrap();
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
            "out_dir":"with-inserts","time_budget_s":3,"time_limit_s":60})).await.unwrap().structured_content.unwrap();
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
        client.cancel().await.unwrap();
    }).await.unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn lightburn_units_nest_and_export_without_losing_project_settings() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace = std::env::temp_dir().join(format!(
        "nestbolt-mcp-lightburn-{}-{stamp}",
        std::process::id()
    ));
    std::fs::create_dir_all(&workspace).unwrap();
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
    let workspace = std::env::temp_dir().join(format!("nestbolt-mcp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&workspace);
    std::fs::create_dir_all(&workspace).unwrap();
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
        assert_eq!(retraced["imports"][0]["report"]["entries"][overlap],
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
    let _ = std::fs::remove_dir_all(&workspace);
}

#[tokio::test(flavor = "current_thread")]
async fn lightburn_import_diagnostics_reach_mcp_and_saved_library() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace = std::env::temp_dir().join(format!(
        "nestbolt-mcp-diagnostics-{}-{stamp}",
        std::process::id()
    ));
    std::fs::create_dir_all(&workspace).unwrap();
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
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace =
        std::env::temp_dir().join(format!("nestbolt-mcp-shop-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&workspace).unwrap();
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
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace = std::env::temp_dir().join(format!(
        "nestbolt-mcp-anchor-{}-{stamp}",
        std::process::id()
    ));
    std::fs::create_dir_all(&workspace).unwrap();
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
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let workspace =
        std::env::temp_dir().join(format!("nestbolt-mcp-keep-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&workspace).unwrap();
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
    let workspace =
        std::env::temp_dir().join(format!("nestbolt-mcp-first-use-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&workspace);
    std::fs::create_dir_all(&workspace).unwrap();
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
        assert!(size < 18_000, "the tool list is {size} bytes");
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
        // A roll needs no length, and the summary says how much to cut off: three rows of two.
        let rolled = nest(json!({"parts": [{"id": "parts-1", "quantity": 6, "rotations": [0, 180]}],
            "sheets": [{"width_mm": 170, "roll": true}], "spacing_mm": 2})).await.unwrap().structured_content.unwrap();
        let summary = rolled["summary"].as_str().unwrap();
        assert!(summary.contains(" Cut 0.19 m off the roll."), "{summary}");
        assert_eq!(rolled["cut_off"][0]["width_mm"], 170.0);
        // A layout from elsewhere has to say what it was made from.
        std::fs::copy(workspace.join(layout.as_str().unwrap()), workspace.join("moved.json")).unwrap();
        let alone = refusal(call("validate_layout", json!({"layout_path": "moved.json"})).await);
        assert!(alone.contains("give library_path and request"), "{alone}");
        client.cancel().await.unwrap();
    })
    .await
    .expect("MCP session timed out");
    let _ = std::fs::remove_dir_all(&workspace);
}

/// Without a place for every part the refusal holds what an agent needs for its next
/// call, and one field takes the layout without them.
#[tokio::test(flavor = "current_thread")]
async fn parts_without_a_place_are_named_and_one_field_takes_the_others_over_stdio() {
    let workspace =
        std::env::temp_dir().join(format!("nestbolt-mcp-missing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&workspace);
    std::fs::create_dir_all(&workspace).unwrap();
    let drawing = r#"<svg xmlns="http://www.w3.org/2000/svg" width="400mm" height="200mm" viewBox="0 0 400 200">
        <rect width="100" height="100"/><rect y="150" width="400" height="20"/></svg>"#;
    std::fs::write(workspace.join("shop.svg"), drawing).unwrap();
    timeout(Duration::from_secs(240), async {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"));
        command.env("NESTBOLT_WORKSPACE", &workspace);
        let client = ().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
        let call = |name: &'static str, value: Value| {
            let client = &client;
            async move {
                client
                    .call_tool(CallToolRequestParams::new(name).with_arguments(args(value)))
                    .await
                    .unwrap()
            }
        };
        call("import_parts", json!({"paths": ["shop.svg"], "library_path": "shop.json"})).await;
        let nest = |request: &Value| {
            call("nest", json!({"library_path": "shop.json", "request": request, "time_budget_s": 1, "time_limit_s": 60, "out_dir": "run"}))
        };
        let sheet = json!({"width_mm": 230, "height_mm": 230, "count": 2, "margins_mm": 5});
        let request = |squares: u32, bars: u32| {
            let parts = json!([{"id": "shop-1", "quantity": squares}, {"id": "shop-2", "quantity": bars}]);
            json!({"parts": parts, "sheets": [sheet], "spacing_mm": 1})
        };
        // (squares, bars, what the refusal says, its code and reason, the parts that are missing, searched)
        for (squares, bars, words, code, reason, parts, searched) in [
            (4, 1, "shop-2 is 400.0 × 20.0 mm; the largest sheet has 220.0 × 220.0 mm", "part_too_large", "too_large", json!([["shop-2", 1, 1]]), false),
            (12, 0, "At least 3 sheets of the largest size are needed", "parts_missing", "too_little_area", json!([]), false),
            (9, 0, "Missing: 1 × shop-1", "parts_missing", "not_found", json!([["shop-1", 1, 9]]), true),
        ] {
            let reply = nest(&request(squares, bars)).await;
            let data = reply.structured_content.clone().unwrap();
            let said = refusal(Ok::<_, ()>(reply));
            assert!(said.contains(words), "{said}");
            assert!(said.contains("add \"allow_missing\": true to the request"), "{said}");
            assert_eq!(said.contains("\"time_budget_s\": 4"), searched, "{said}");
            let error = &data["error"];
            assert_eq!((&error["message"], &error["code"]), (&json!(said), &json!(code)));
            assert_eq!(error["part"], if code == "part_too_large" { json!("shop-2") } else { Value::Null });
            let missing = &error["missing"];
            assert_eq!((&missing["reason"], &missing["searched"]), (&json!(reason), &json!(searched)));
            let named = missing["parts"].as_array().unwrap().iter();
            let named: Vec<_> = named.map(|p| json!([p["id"], p["missing"], p["requested"]])).collect();
            assert_eq!(json!(named), parts);
            assert!(!workspace.join("run/layout.json").exists());
        }

        let mut some = request(9, 1);
        some["allow_missing"] = json!(true);
        let reply = nest(&some).await;
        assert_ne!(reply.is_error, Some(true), "{reply:?}");
        let nested = reply.structured_content.unwrap();
        let summary = nested["summary"].as_str().unwrap();
        assert!(summary.starts_with("8 of 10 parts are on 2 sheets"), "{summary}");
        assert!(summary.contains("1 × shop-1 and 1 × shop-2 are missing."), "{summary}");
        assert_eq!(nested["validation"]["valid"], false);
        assert_eq!(nested["missing"]["parts"][1]["reason"], "too_large");
        assert_eq!(nested["files"].as_array().unwrap().len(), 4);
        // The yes is kept with the run, so its folder is enough for the next step.
        let checked = call("validate_layout", json!({"layout_path": "run"})).await.structured_content.unwrap();
        assert_eq!((&checked["valid"], &checked["missing"]), (&json!(false), &nested["missing"]));
        let exported = call("export_layout", json!({"layout_path": "run", "out_dir": "again"})).await;
        assert_ne!(exported.is_error, Some(true), "{exported:?}");
        let quoted = call("quote_layout", json!({"layout_path": "run"})).await.structured_content.unwrap();
        assert_eq!(quoted["quote"]["placed_parts"], 8);
        client.cancel().await.unwrap();
    })
    .await
    .expect("MCP session timed out");
    let _ = std::fs::remove_dir_all(&workspace);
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

#[tokio::test(flavor = "current_thread")]
async fn a_parts_list_sets_quantities_and_adds_rectangles_over_stdio() {
    let workspace = std::env::temp_dir().join(format!("nestbolt-mcp-list-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&workspace);
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/parts.svg"),
        workspace.join("parts.svg"),
    )
    .unwrap();
    std::fs::write(
        workspace.join("order.csv"),
        "Part,Length,Width,Qty\nframe,,,1\nSpacer,30,20,2\ngusset,,,4\n",
    )
    .unwrap();
    std::fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cli/tests/fixtures/kitchen.xlsx"
        ),
        workspace.join("kitchen.xlsx"),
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
        let missing = refusal(call("import_parts", json!({"paths": ["parts.svg", "order.csv"]})).await);
        assert!(missing.contains("line 4 (gusset, 4)") && missing.contains("skip_rows"), "{missing}");
        let listed = call("import_parts", json!({"paths": ["parts.svg", "order.csv"], "skip_rows": true, "sets": 2}));
        let listed = listed.await.unwrap().structured_content.unwrap();
        let quantities: Vec<_> = listed["parts"].as_array().unwrap().iter()
            .map(|p| (p["id"].as_str().unwrap(), p["listed_quantity"].as_u64())).collect();
        assert_eq!(quantities, [("parts-1", Some(2)), ("parts-2", None), ("parts-3", None), ("parts-4", None), ("Spacer", Some(4))]);
        assert!(listed["warnings"].to_string().contains("LEFT OUT line 4 (gusset, 4)"), "{listed}");

        // Without parts, a request nests the list; rows can also be typed in the call.
        let request = json!({"sheets": [{"width_mm": 600, "height_mm": 400}], "spacing_mm": 1});
        let nested = call("nest", json!({"library_path": listed["library_path"], "request": request, "time_budget_s": 1}));
        let nested = nested.await.unwrap().structured_content.unwrap();
        assert_eq!(nested["validation"]["metrics"]["placed_parts"], 6, "{nested}");
        let typed = json!({"list_text": "name,length,width,quantity\nShelf,20,10,6\nFoot,Ø1,,4\n", "list_unit_mm": 25.4});
        let refused = refusal(call("import_parts", typed).await);
        assert!(refused.contains("a size needs two sides"), "{refused}");
        let typed = json!({"list_text": "name,length,width,quantity\nShelf,20,10,6\n", "list_unit_mm": 25.4});
        let typed = call("import_parts", typed).await.unwrap().structured_content.unwrap();
        assert_eq!((&typed["parts"][0]["width_mm"], &typed["parts"][0]["listed_quantity"]), (&json!(508.0), &json!(6)));
        assert_eq!(typed["library_path"], "nestbolt/list-library-1.json");
        let prices = refusal(call("import_parts", json!({"paths": ["kitchen.xlsx"], "list_sheet": "Preise"})).await);
        assert!(prices.contains(r#"no part is called "Birke 18""#), "{prices}");
        let kitchen = call("import_parts", json!({"paths": ["kitchen.xlsx"], "material": "hdf"})).await.unwrap();
        let kitchen = kitchen.structured_content.unwrap();
        assert_eq!((&kitchen["parts"][0]["id"], &kitchen["parts"][0]["listed_quantity"]), (&json!("Rückwand"), &json!(2)));
        let nothing = refusal(call("import_parts", json!({})).await);
        assert!(nothing.contains("or list_text"), "{nothing}");
        let no_list = refusal(call("import_parts", json!({"paths": ["parts.svg"], "sets": 2})).await);
        assert!(no_list.contains("are for a parts list"), "{no_list}");
        client.cancel().await.unwrap();
    })
    .await
    .unwrap();
    std::fs::remove_dir_all(&workspace).unwrap();
}

/// Files of one name, a part that is a ring by mistake, a wrong unit, and files that
/// are cut short or no drawings.
#[tokio::test(flavor = "current_thread")]
async fn drawings_from_other_people_are_told_apart_and_put_right_over_stdio() {
    let workspace =
        std::env::temp_dir().join(format!("nestbolt-mcp-drawings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&workspace);
    let svg = |shapes: &str| {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="300mm" height="200mm" viewBox="0 0 300 200" fill="none" stroke="black">{shapes}</svg>"#
        )
    };
    let twice =
        r#"<rect width="100" height="60"/><rect x="0.3" y="0.3" width="99.4" height="59.4"/>"#;
    let inches = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nCIRCLE\n8\n0\n10\n0\n20\n0\n40\n40\n0\nENDSEC\n0\nEOF\n";
    let holes = r#"<g id="Cutouts"><circle cx="20" cy="20" r="5"/></g><g id="Body"><rect width="70" height="40"/></g>"#;
    for (name, content) in [
        ("ada/door.svg", svg(twice)),
        ("ben/door.svg", svg(r#"<rect width="80" height="50"/>"#)),
        ("disc.dxf", inches.to_owned()),
        ("short.dxf", inches[..inches.len() - 24].to_owned()),
        ("plate.svg", svg(holes)),
        ("logo.svg", "GIF89a".to_owned()),
    ] {
        let path = workspace.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    timeout(Duration::from_secs(90), async {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"));
        command.env("NESTBOLT_WORKSPACE", &workspace);
        let client = ().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
        let import = |value: Value| {
            let client = &client;
            async move {
                let call = CallToolRequestParams::new("import_parts").with_arguments(args(value));
                client.call_tool(call).await
            }
        };
        let doors = json!(["ada/door.svg", "ben/door.svg"]);
        let read = import(json!({"paths": doors}))
            .await
            .unwrap()
            .structured_content
            .unwrap();
        let ids = |read: &Value| -> Vec<String> {
            let parts = read["parts"].as_array().unwrap().iter();
            parts
                .map(|p| format!("{} {}", p["id"].as_str().unwrap(), p["holes"]))
                .collect()
        };
        assert_eq!(ids(&read), ["ada/door-1 1", "ben/door-1 0"]);
        assert_eq!(read["parts"][0]["source"], "ada/door.svg#rect-2");
        let said = read["warnings"][0].as_str().unwrap();
        assert!(
            said.contains(r#""ada/door-1" is a ring only 0.3 mm wide"#)
                && said.contains("solid_parts"),
            "{said}"
        );
        let entry = &read["imports"][0]["report"]["entries"][0];
        assert_eq!(
            (&entry["kind"], &entry["parts"]),
            (&json!("thin_rings"), &json!(["ada/door-1"]))
        );
        let read = import(json!({"paths": doors, "solid_parts": ["ada/door-1"]}))
            .await
            .unwrap();
        let read = read.structured_content.unwrap();
        assert_eq!(ids(&read), ["ada/door-1 0", "ben/door-1 0"]);

        let disc = import(json!({"paths": ["disc.dxf"], "scale": 1.0 / 25.4}))
            .await
            .unwrap();
        let disc = disc.structured_content.unwrap();
        assert!(
            (disc["parts"][0]["width_mm"].as_f64().unwrap() - 80.0).abs() < 0.01,
            "{disc}"
        );
        assert!(
            disc["warnings"][0]
                .as_str()
                .unwrap()
                .contains("multiplied by 0.03937"),
            "{disc}"
        );
        let plate = import(json!({"paths": ["plate.svg"]}))
            .await
            .unwrap()
            .structured_content
            .unwrap();
        assert_eq!(ids(&plate), ["plate-1 1"]);
        assert!(
            plate["warnings"][0]
                .as_str()
                .unwrap()
                .contains("choose the layers to cut"),
            "{plate}"
        );

        for (paths, message) in [
            (json!(["short.dxf"]), "the file is cut short"),
            (
                json!(["logo.svg"]),
                "logo.svg: this is a picture, not a drawing",
            ),
            (
                json!(["disc.dxf", "./disc.dxf"]),
                "./disc.dxf is given twice",
            ),
        ] {
            let error = refusal(import(json!({"paths": paths})).await);
            assert!(error.contains(message), "{error}");
        }
        client.cancel().await.unwrap();
    })
    .await
    .expect("MCP session timed out");
    std::fs::remove_dir_all(&workspace).unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn names_labels_and_a_job_sheet_tell_the_pieces_apart_over_stdio() {
    let workspace =
        std::env::temp_dir().join(format!("nestbolt-mcp-job-sheet-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&workspace);
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/parts.svg"),
        workspace.join("parts.svg"),
    )
    .unwrap();
    timeout(Duration::from_secs(120), async {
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
        let imported = call("import_parts", json!({"paths": ["parts.svg"]})).await.unwrap().structured_content.unwrap();
        let nested = call("nest", json!({"library_path": imported["library_path"], "time_budget_s": 1, "time_limit_s": 30, "inches": true,
            "request": {"name": "Emma's box", "labels": {"text": "name"}, "sheets": [{"width_mm": 600, "height_mm": 400}],
                "parts": [{"id": "parts-1", "quantity": 2, "name": "Lid (Emma)"}, {"id": "parts-2", "quantity": 3}]}}))
            .await.unwrap().structured_content.unwrap();
        let read = |value: &Value| std::fs::read_to_string(workspace.join(value.as_str().unwrap())).unwrap();
        // The same numbers and names in the reply, on paper and in the table.
        assert_eq!(nested["part_names"][0], json!({"id": "parts-1", "number": 1, "name": "Lid (Emma)"}));
        assert_eq!(nested["sheets"][0]["parts"], json!({"parts-1": 2, "parts-2": 3}));
        let summary = nested["summary"].as_str().unwrap();
        assert!(summary.contains("Print job-sheet.html to see which piece is which. 5 pieces have a label on layer LABEL"), "{summary}");
        let sheet = read(&nested["job_sheet"]);
        assert!(sheet.contains("Emma&#39;s box") && sheet.contains("Lid (Emma)") && sheet.contains("23.622 × 15.748 in"));
        assert!(read(&nested["parts_table"]).contains("\r\n1,1,Lid (Emma),parts-1,2,"));
        assert_eq!(nested["labels"]["copies"], 5);
        assert!(read(&nested["files"][0]).contains("<g id=\"LABEL\""));

        // Other labels for the finished layout, or none.
        let export = |out: &'static str, labels: Value| call("export_layout", json!({"layout_path": nested["layout_path"], "out_dir": out, "labels": labels}));
        let plain = export("plain", json!("none")).await.unwrap().structured_content.unwrap();
        assert!(!read(&plain["files"][0]).contains("LABEL") && plain["labels"].is_null());
        assert!(read(&plain["job_sheet"]).contains("600 × 400 mm"));
        let numbers = export("numbers", json!("number")).await.unwrap().structured_content.unwrap();
        assert!(numbers["summary"].as_str().unwrap().contains("5 pieces have a label"));
        assert_ne!(read(&numbers["files"][0]), read(&nested["files"][0]));
        let refused = refusal(export("wrong", json!("both")).await);
        assert!(refused.contains("\"number\", \"name\" or \"none\""), "{refused}");
        assert!(!workspace.join("wrong").exists());

        // A reply without all the names says so.
        assert!(nested.get("part_names_truncated").is_none());
        let rows: String = (0..201).map(|i| format!("Tag {i},10,10,1\n")).collect();
        let listed = call("import_parts", json!({"list_text": format!("name,length,width,quantity\n{rows}")})).await.unwrap().structured_content.unwrap();
        let tags = call("nest", json!({"library_path": listed["library_path"], "time_budget_s": 1, "time_limit_s": 60,
            "request": {"mode": "fill_area", "sheets": [{"width_mm": 50, "height_mm": 50, "count": 1}]}}))
            .await.unwrap().structured_content.unwrap();
        assert_eq!(tags["part_names"].as_array().unwrap().len(), 200);
        assert_eq!(tags["part_names_truncated"], true);
        assert_eq!(read(&tags["parts_table"]).lines().count(), 202);
        client.cancel().await.unwrap();
    })
    .await
    .expect("MCP session timed out");
    let _ = std::fs::remove_dir_all(&workspace);
}

#[tokio::test(flavor = "current_thread")]
async fn refusals_have_a_code_and_the_report_repeats_what_the_import_said() {
    let workspace = std::env::temp_dir().join(format!("nestbolt-mcp-codes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&workspace);
    std::fs::create_dir_all(&workspace).unwrap();
    // No units, and a note beside the outline.
    let corners = [(0, 0), (100, 0), (100, 80), (0, 80)];
    let corners = corners.map(|(x, y)| format!("10\n{x}\n20\n{y}\n")).concat();
    let plate = format!(
        "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\nPLATE\n90\n4\n70\n1\n{corners}\
         0\nTEXT\n8\nNOTES\n10\n5\n20\n5\n40\n3\n1\n2 mm steel\n0\nENDSEC\n0\nEOF\n"
    );
    std::fs::write(workspace.join("plate.dxf"), plate).unwrap();
    std::fs::write(workspace.join("broken.svg"), "<svg").unwrap();
    std::fs::write(
        workspace.join("order.csv"),
        "name,quantity\nplate,3\nlid,1\n",
    )
    .unwrap();
    timeout(Duration::from_secs(90), async {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"));
        command.env("NESTBOLT_WORKSPACE", &workspace);
        let client = ().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();
        let call = |name: &'static str, value: Value| { let client = &client; async move {
            client.call_tool(CallToolRequestParams::new(name).with_arguments(args(value))).await.unwrap()
        }};
        let failed = |reply: rmcp::model::CallToolResult| {
            assert_eq!(reply.is_error, Some(true), "{reply:?}");
            let error = reply.structured_content.unwrap()["error"].clone();
            assert_eq!(error["message"], reply.content[0].as_text().unwrap().text);
            [&error["code"], &error["file"], &error["part"]].map(|v| v.as_str().unwrap_or("").to_owned())
        };
        let broken = call("import_parts", json!({"paths": ["plate.dxf", "broken.svg"]})).await;
        assert_eq!(failed(broken), ["file_refused", "broken.svg", ""]);
        let missing = call("import_parts", json!({"paths": ["plat.dxf"]})).await;
        assert_eq!(failed(missing), ["cannot_read", "plat.dxf", ""]);
        let rows = call("import_parts", json!({"paths": ["plate.dxf", "order.csv"]})).await;
        assert_eq!(failed(rows), ["file_refused", "order.csv", ""]);
        let imported = call("import_parts", json!({"paths": ["plate.dxf", "order.csv"], "skip_rows": true})).await;
        let imported = imported.structured_content.unwrap();
        let nest = |width: u32| call("nest", json!({"library_path": imported["library_path"], "out_dir": "run",
            "request": {"sheets": [{"width_mm": width, "height_mm": 400}]}, "time_budget_s": 1, "time_limit_s": 30}));
        assert_eq!(failed(nest(70).await), ["part_too_large", "", "plate-1"]);
        assert!(!workspace.join("run").exists());

        let nested = nest(600).await.structured_content.unwrap();
        let report: Value = serde_json::from_slice(&std::fs::read(workspace.join("run/report.json")).unwrap()).unwrap();
        let said = report["warnings"].as_array().unwrap();
        for (file, words) in [("plate.dxf", "no drawing units"), ("plate.dxf", "NOTES"), ("order.csv", "LEFT OUT line 3")] {
            let found = said.iter().any(|w| w["file"] == file && w["message"].as_str().unwrap().contains(words));
            assert!(found, "{file}, {words}: {said:?}");
        }
        assert_eq!(nested["warnings"], report["warnings"]);
        assert_eq!(failed(nest(600).await), ["already_exists", "run", ""]);
        // A file where the folder should be, which nothing may replace.
        let onto_file = call("export_layout", json!({"layout_path": "run", "out_dir": "order.csv"})).await;
        let [code, file, _] = failed(onto_file);
        assert!(code == "already_exists" && file.ends_with("order.csv"), "{code}, {file}");
        client.cancel().await.unwrap();
    })
    .await
    .expect("MCP session timed out");
    let _ = std::fs::remove_dir_all(&workspace);
}

#[tokio::test(flavor = "current_thread")]
async fn a_run_of_the_command_line_needs_only_its_folder() {
    let workspace = std::env::temp_dir().join(format!("nestbolt-mcp-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&workspace);
    std::fs::create_dir_all(&workspace).unwrap();
    let example = include_bytes!("../../../examples/parts.svg");
    std::fs::write(workspace.join("parts.svg"), example).unwrap();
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
                    .unwrap()
            }
        };
        let imported = call(
            "import_parts",
            json!({"paths": ["parts.svg"], "library_path": "library.json"}),
        )
        .await;
        assert_ne!(imported.is_error, Some(true), "{imported:?}");
        let request = json!({"parts": [{"id": "parts-1", "quantity": 2}],
            "sheets": [{"width_mm": 600, "height_mm": 400}]});
        let nested = call(
            "nest",
            json!({"library_path": "library.json", "request": request, "out_dir": "run",
            "time_budget_s": 1, "time_limit_s": 30}),
        )
        .await;
        assert_ne!(nested.is_error, Some(true), "{nested:?}");
        // The command line keeps copies of the library and the request, and no run.json.
        let run = workspace.join("run");
        std::fs::remove_file(run.join("run.json")).unwrap();
        let alone = refusal(Ok::<_, ()>(
            call("validate_layout", json!({"layout_path": "run"})).await,
        ));
        assert!(alone.contains("give library_path and request"), "{alone}");
        std::fs::rename(workspace.join("library.json"), run.join("library.json")).unwrap();
        std::fs::write(run.join("request.json"), request.to_string()).unwrap();
        for path in ["run", "run/layout.json"] {
            let checked = call("validate_layout", json!({"layout_path": path})).await;
            assert_eq!(checked.structured_content.unwrap()["valid"], true, "{path}");
        }
        let quoted = call("quote_layout", json!({"layout_path": "run"})).await;
        assert!(quoted.structured_content.unwrap()["quote"].is_object());
        client.cancel().await.unwrap();
    })
    .await
    .expect("MCP session timed out");
    let _ = std::fs::remove_dir_all(&workspace);
}
