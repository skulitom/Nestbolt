use nestbolt_core::{
    import::Options,
    project::{Library, Request},
};
use nestbolt_validator::{
    Footprint, RigidTransform,
    job::{Layout, Placement, Sheet},
};
use serde_json::json;

#[test]
fn final_common_starts_are_exported_from_each_copy_and_offcuts_use_reserved_space() {
    let library = Library::import(
        &[(
            "panel.svg".into(),
            include_str!("fixtures/common-panels.svg").into(),
        )],
        &Options::default(),
    )
    .unwrap();
    let request:Request=serde_json::from_value(json!({"parts":[{"id":"panel-1","quantity":2}],
        "sheets":[{"width_mm":100,"height_mm":50}],"common_line":{"kerf_mm":0.2},"lead_in":{"kerf_mm":0.2},"edge_spacing_mm":1})).unwrap();
    let prepared = request.prepare(&library).unwrap();
    let bounds = Footprint::from_polygons(
        &prepared.job.parts[0].geometry,
        prepared.job.units,
        RigidTransform::default(),
    )
    .unwrap()
    .bounds();
    let layout = Layout {
        version: 1,
        units: prepared.job.units,
        sheets: vec![Sheet {
            id: "sheet-0".into(),
            stock_id: "sheet-type-1".into(),
        }],
        placements: [0.0, 40.2]
            .iter()
            .enumerate()
            .map(|(i, x)| Placement {
                part_id: "panel-1".into(),
                copy_index: i as u32,
                sheet_id: "sheet-0".into(),
                transform: RigidTransform {
                    translation: [5.0 + x - bounds[0], 5.0 - bounds[1]],
                    ..Default::default()
                },
            })
            .collect(),
    };
    let checked = prepared.report(&layout).unwrap();
    let leads = checked.lead_in.as_ref().unwrap();
    assert_eq!(leads.reserved_contours, 2);
    assert_eq!(leads.flagged_contours, 0);
    assert!((checked.common_line.as_ref().unwrap()[0].saved_length_mm - 30.0).abs() < 0.01);
    let options = nestbolt_core::offcut::Options {
        min_area_mm2: 0.0,
        min_dimension_mm: 0.0,
        ..Default::default()
    };
    let slab =
        nestbolt_core::offcut::for_request(&request, &library, &layout, None, options).unwrap();
    let metrics = checked.validation.metrics.as_ref().unwrap();
    assert!((slab.total_area_mm2 - metrics.trailing_offcut_area).abs() < 0.01);
    let quote = nestbolt_core::quote::for_request(&request, &library, &layout, &Default::default())
        .unwrap();
    assert_eq!(quote.trailing_offcut_area_mm2, metrics.trailing_offcut_area);
    let exact = nestbolt_core::offcut::for_request(
        &request,
        &library,
        &layout,
        None,
        nestbolt_core::offcut::Options {
            mode: nestbolt_core::offcut::OffcutMode::Exact,
            ..options
        },
    )
    .unwrap();
    assert!(!exact.remnants.is_empty());
    for allowance in leads.allowances() {
        let owner = layout
            .placements
            .iter()
            .find(|p| p.part_id == allowance.part_id && p.copy_index == allowance.copy_index)
            .unwrap();
        let paths = allowance
            .paths
            .iter()
            .map(|p| p.transformed(owner.transform, layout.units).unwrap())
            .collect::<Vec<_>>();
        let cut = nestbolt_validator::leads::footprint(&paths, allowance.kerf_mm).unwrap();
        for remnant in &exact.remnants {
            let material = Footprint::from_polygons(
                &remnant.outline_mm,
                layout.units,
                RigidTransform {
                    translation: remnant.origin_mm,
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(cut.compare(&material, 0.0).unwrap().overlap_area, 0.0);
        }
    }
    let review = checked.review(&layout, "sheet-0").unwrap();
    assert!(!review.common.is_empty());
    let text = library
        .export_sheet(&request, &layout, "sheet-0", "svg", Some(false))
        .unwrap();
    let xml = roxmltree::Document::parse(&text).unwrap();
    for (p, lead) in layout.placements.iter().zip(&review.leadin) {
        let id = format!("{}#{}", p.part_id, p.copy_index);
        let d = xml
            .descendants()
            .find(|n| n.attribute("id") == Some(&id))
            .unwrap()
            .attribute("d")
            .unwrap();
        let svgtypes::PathSegment::MoveTo { x, y, .. } =
            svgtypes::PathParser::from(d).next().unwrap().unwrap()
        else {
            panic!("missing start")
        };
        let end = lead.end();
        assert!((x - end[0]).hypot(y - (50.0 - end[1])) < 1e-6);
    }
    assert!(text.contains("id=\"COMMON\""));
    assert!(text.contains("id=\"LEADIN\""));
    let files = library
        .export_files(&request, &layout, None, Some(false))
        .unwrap();
    assert_eq!(files[0].text, text);
    assert!(files[1].text.contains("LEADIN"));
    assert!((checked.validation.metrics.unwrap().placed_area - 2400.0).abs() < 1e-6);
}

#[test]
fn lead_request_rejects_invalid_options_and_accepts_preserved_project_sidecars() {
    let svg = Library::import(
        &[(
            "panel.svg".into(),
            include_str!("fixtures/common-panels.svg").into(),
        )],
        &Options::default(),
    )
    .unwrap();
    for lead in [
        json!({"kerf_mm":0}),
        json!({"kerf_mm":0.2,"length_mm":0.4}),
        json!({"kerf_mm":0.2,"hole_angle_degrees":91}),
    ] {
        let r: Request = serde_json::from_value(
            json!({"sheets":[{"width_mm":100,"height_mm":50}],"lead_in":lead}),
        )
        .unwrap();
        assert!(r.prepare(&svg).is_err());
    }
    let r:Request=serde_json::from_value(json!({"sheets":[{"width_mm":100,"height_mm":50}],"common_line":{"kerf_mm":0.3},"lead_in":{"kerf_mm":0.2}})).unwrap();
    assert!(
        r.prepare(&svg)
            .err()
            .unwrap()
            .to_string()
            .contains("same kerf")
    );
    let r: Request = serde_json::from_value(json!({"sheets":[{"width_mm":100,"height_mm":50}],
        "common_line":{"tool_paths":true},"lead_in":{"kerf_mm":0.2}}))
    .unwrap();
    assert!(
        r.prepare(&svg)
            .err()
            .unwrap()
            .to_string()
            .contains("tool-path")
    );
    let lb = Library::import(
        &[(
            "project.lbrn2".into(),
            include_str!("fixtures/roundtrip.lbrn2").into(),
        )],
        &Options::default(),
    )
    .unwrap();
    let r: Request = serde_json::from_value(
        json!({"sheets":[{"width_mm":100,"height_mm":50}],"lead_in":{"kerf_mm":0.2}}),
    )
    .unwrap();
    assert!(r.prepare(&lb).is_ok());
}

/// A plate with two round holes, and a request for copies of it with leads.
fn plates(quantity: u32, more: serde_json::Value) -> (Library, Request) {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="30mm" viewBox="0 0 40 30"><path d="M0 0H40V30H0Z"/><circle cx="12" cy="15" r="6"/><circle cx="28" cy="15" r="6"/></svg>"#;
    let library =
        Library::import(&[("plate.svg".into(), svg.into())], &Options::default()).unwrap();
    let mut request = json!({"parts":[{"id":library.parts[0].id,"quantity":quantity}],
        "sheets":[{"width_mm":100,"height_mm":100}],"spacing_mm":1,"lead_in":{"kerf_mm":0.2}});
    for (key, value) in more.as_object().unwrap() {
        request[key] = value.clone();
    }
    (library, serde_json::from_value(request).unwrap())
}

fn short() -> nestbolt_core::sheets::Options {
    nestbolt_core::sheets::Options {
        seconds: 0.5,
        timing: nestbolt_core::clock::Timing::Work,
        time_limit: Some(30.0),
        ..Default::default()
    }
}

#[test]
fn a_run_says_when_the_search_is_over_and_the_leads_are_checked() {
    let stages = |more: serde_json::Value, searches: usize| {
        let (library, request) = plates(3, more);
        let mut told: Vec<nestbolt_core::sheets::Progress> = vec![];
        let (result, _) = request
            .prepare(&library)
            .unwrap()
            .optimize_best(short(), searches, |p| told.push(*p))
            .unwrap();
        if let [.., before, last] = &told[..]
            && last.stage == "leads"
        {
            // The layout that was told last, on a clock that does not go back.
            assert_eq!(
                (before.sheets, before.material),
                (last.sheets, last.material)
            );
            assert!(last.elapsed_seconds >= before.elapsed_seconds, "{told:?}");
            // The work clock, not the real seconds, which differ each time.
            if searches == 1 {
                let work = result.work.max(before.elapsed_seconds);
                assert_eq!(last.elapsed_seconds, work);
            }
        }
        (told.iter().map(|p| p.stage).collect::<Vec<_>>(), result)
    };
    let (_, found) = stages(json!({}), 1);
    let kept = serde_json::to_value(&found.layout).unwrap();
    for (more, searches) in [
        (json!({}), 1),
        (json!({}), 3),
        (json!({"placement_anchor":"bottom-right"}), 1),
        (json!({"keep":kept}), 1),
    ] {
        let (said, _) = stages(more.clone(), searches);
        let leads = said.iter().filter(|s| **s == "leads").count();
        assert_eq!((leads, said.last()), (1, Some(&"leads")), "{more} {said:?}");
    }
    let (said, _) = stages(json!({"lead_in":null}), 1);
    assert!(!said.is_empty() && !said.contains(&"leads"), "{said:?}");
}

#[test]
fn files_after_a_search_use_its_check_and_no_other_layout() {
    let cuts = json!({"offcut_line":{},"skeleton_cuts":{"pieces":3}});
    let (library, request) = plates(2, cuts);
    let prepared = request.prepare(&library).unwrap();
    let (result, mut report) = prepared.optimize(short(), |_, _| {}).unwrap();
    let text = |files: Vec<nestbolt_core::project::ExportFile>| -> Vec<_> {
        files.into_iter().map(|f| (f.name, f.text)).collect()
    };
    let again = library.export_files(&request, &result.layout, None, None);
    let found = library.export_nested(&request, (&prepared, &result.layout, &report), None, None);
    let found = text(found.unwrap());
    for layer in ["LEADIN", "OFFCUT", "SKELETON"] {
        assert!(
            found.iter().all(|(_, text)| text.contains(layer)),
            "{layer}"
        );
    }
    assert_eq!(found, text(again.unwrap()));
    // The check is not made anew: what the report says is drawn.
    let leads = report.lead_in.take();
    let none = library.export_nested(&request, (&prepared, &result.layout, &report), None, None);
    assert!(!text(none.unwrap())[0].1.contains("LEADIN"));
    report.lead_in = leads;
    // A report answers for the layout that it checked, to the last digit.
    let mut moved = result.layout.clone();
    moved.placements[0].transform.translation[0] += 1e-9;
    let error = library
        .export_nested(&request, (&prepared, &moved, &report), None, None)
        .unwrap_err();
    assert!(error.to_string().contains("another layout"), "{error}");
}

#[test]
fn a_check_of_the_leads_past_the_time_limit_is_named() {
    use nestbolt_core::project::lead_time_note;
    assert_eq!(
        lead_time_note(Some(13.2), 17.2, 10.0),
        " The leads took another 13 s to check, beyond the 10 s for the search."
    );
    for (checking, all, limit) in [
        (Some(13.2), 17.2, 60.0), // within the limit
        (Some(0.9), 10.9, 10.0),  // not worth a word
        (Some(0.2), 14.0, 10.0),  // the search itself took longer
        (None, 17.2, 10.0),       // no leads
    ] {
        assert_eq!(lead_time_note(checking, all, limit), "", "{checking:?}");
    }
}
