use nestbolt_core::{
    import::Options,
    lightburn::Document,
    project::{Library, Request},
};
use nestbolt_validator::{
    RigidTransform, Units,
    job::{Layout, Placement, Sheet},
};

const SOURCE: &str = include_str!("fixtures/roundtrip.lbrn2");

fn fixture() -> (Library, Request, Layout) {
    let library = Library::import(
        &[("roundtrip.lbrn2".into(), SOURCE.into())],
        &Options::default(),
    )
    .unwrap();
    assert_eq!(library.parts.len(), 3);
    let request: Request = serde_json::from_value(serde_json::json!({
        "sheets":[{"width_mm":40,"height_mm":32}], "spacing_mm":1,"edge_spacing_mm":0.5
    }))
    .unwrap();
    let layout = Layout {
        version: 1,
        units: Units::Mm,
        sheets: (0..3)
            .map(|i| Sheet {
                id: format!("s{i}"),
                stock_id: "sheet-type-1".into(),
            })
            .collect(),
        placements: library
            .parts
            .iter()
            .enumerate()
            .map(|(i, p)| Placement {
                part_id: p.id.clone(),
                copy_index: 0,
                sheet_id: format!("s{i}"),
                transform: RigidTransform {
                    translation: [1.0 - p.bounds_mm[0], 1.0 - p.bounds_mm[1]],
                    ..Default::default()
                },
            })
            .collect(),
    };
    (library, request, layout)
}

#[test]
fn rigid_components_and_source_settings_survive_library_and_per_sheet_exports() {
    let (library, request, layout) = fixture();
    assert_eq!(library.parts[0].geometry().len(), 2);
    assert_eq!(library.parts[0].area_mm2, 200.0);
    let library: Library = serde_json::from_str(&serde_json::to_string(&library).unwrap()).unwrap();
    let project = library.lightburn.as_ref().unwrap();
    assert_eq!(project.xml, SOURCE);
    assert_eq!(project.fixed_top_level, 1);
    assert_eq!(project.layers[0].kerf_mm, 0.2);
    let (job, _) = request.job(&library).unwrap();
    assert_eq!(job.parts[0].geometry.len(), 2);
    assert!(
        nestbolt_validator::job::validate(&job, &layout)
            .unwrap()
            .valid
    );
    let files = library.export_files(&request, &layout, None, None).unwrap();
    assert_eq!(files.len(), 3);
    let source = roxmltree::Document::parse(SOURCE).unwrap();
    let settings: Vec<_> = source
        .root_element()
        .children()
        .filter(|n| {
            n.has_tag_name("CutSetting")
                || n.has_tag_name("CutSetting_Img")
                || n.has_tag_name("Unknown")
                || n.has_tag_name("Notes")
        })
        .map(|n| &SOURCE[n.range()])
        .collect();
    for (i, file) in files.iter().enumerate() {
        assert_eq!(file.name, format!("roundtrip_s{i}.lbrn2"));
        assert!(settings.iter().all(|s| file.text.contains(s)));
        let reread = Document::read(&file.text, 0.005).unwrap();
        assert!(reread.scene.mirror_x);
        assert!(!reread.scene.mirror_y);
        assert!(
            reread
                .scene
                .shapes
                .iter()
                .any(|s| s.fixed && s.bounds_mm == Some([-11.5, -12.0, -8.5, -8.0]))
        );
        assert!(
            reread
                .scene
                .shapes
                .iter()
                .any(|s| s.fixed && s.bounds_mm == Some([0.0, 0.0, 40.0, 32.0]))
        );
    }
    let children = source
        .descendants()
        .find(|n| n.has_tag_name("Children"))
        .unwrap();
    assert!(files[0].text.contains(&SOURCE[children.range()]));
    let backup = source
        .descendants()
        .find(|n| n.has_tag_name("BackupPath"))
        .unwrap();
    assert!(files[1].text.contains(&SOURCE[backup.range()]));
    assert!(!files[2].text.contains("Type=\"Text\""));
    let bitmap = Document::read(&files[2].text, 0.005).unwrap();
    assert!(
        bitmap
            .scene
            .shapes
            .iter()
            .any(|s| s.kind == "Bitmap" && s.bitmap_data_bytes.is_some())
    );
    let no_outline = library
        .export_sheet(&request, &layout, "s0", "lbrn2", Some(false))
        .unwrap();
    assert!(
        !Document::read(&no_outline, 0.005)
            .unwrap()
            .scene
            .shapes
            .iter()
            .any(|s| s.bounds_mm == Some([0.0, 0.0, 40.0, 32.0]))
    );
}

/// The number was the sheet's place in the layout. With `sheet-1` cut, the next nest lists it first, and its new
/// `sheet-0` got the name of the file that was cut.
#[test]
fn a_sheet_keeps_its_file_name_when_another_one_is_cut() {
    let (library, mut request, mut layout) = fixture();
    for sheet in &mut layout.sheets {
        sheet.id = sheet.id.replace('s', "sheet-");
    }
    for placement in &mut layout.placements {
        placement.sheet_id = placement.sheet_id.replace('s', "sheet-");
    }
    let names = |request: &Request, layout: &Layout| -> Vec<String> {
        let files = library.export_files(request, layout, None, None).unwrap();
        files.into_iter().map(|f| f.name).collect()
    };
    assert_eq!(
        names(&request, &layout),
        [
            "roundtrip_sheet-0.lbrn2",
            "roundtrip_sheet-1.lbrn2",
            "roundtrip_sheet-2.lbrn2"
        ]
    );
    request
        .keep_cut_sheets(layout.clone(), vec!["sheet-1".into()])
        .unwrap();
    layout.sheets.swap(0, 1);
    assert_eq!(
        names(&request, &layout),
        ["roundtrip_sheet-0.lbrn2", "roundtrip_sheet-2.lbrn2"]
    );
    assert!(library.lightburn_filename(&layout, "sheet-3").is_err());

    // Windows takes what follows a colon for the name of a hidden stream, and writes an empty file.
    layout.sheets[0].id = "plate:1/a*b".into();
    assert_eq!(
        library.lightburn_filename(&layout, "plate:1/a*b").unwrap(),
        "roundtrip_plate-1-a-b.lbrn2"
    );

    // Two such ids can make one name, and one file would take the other's place.
    let (library, request, mut layout) = fixture();
    for (from, to) in [("s0", "a:1"), ("s1", "a*1")] {
        let sheet = layout.sheets.iter_mut().find(|s| s.id == from).unwrap();
        sheet.id = to.into();
        for p in layout.placements.iter_mut().filter(|p| p.sheet_id == from) {
            p.sheet_id = to.into();
        }
    }
    let error = library.export_files(&request, &layout, None, None);
    let error = error.err().unwrap().to_string();
    assert!(
        error.contains("two sheets would be saved as roundtrip_a-1.lbrn2"),
        "{error}"
    );
}

/// Every character but a-z, A-Z, 0-9, _ and - was a dash, so two projects with Chinese names of one length had one file
/// name. `web/tests/lightburn.spec.ts` holds the app to the same list.
#[test]
fn a_sheet_file_keeps_the_projects_name_in_every_script() {
    for (file, name) in [
        ("法兰盘.lbrn2", "法兰盘"),
        ("Полка 2.lbrn2", "Полка-2"),
        ("cafe\u{301} Übersicht.lbrn2", "cafe\u{301}-Übersicht"),
        ("दरवाज़ा.lbrn2", "दरवाज़ा"),
        ("กล่อง.lbrn2", "กล่อง"),
        ("棚板（大）\u{3000}6㎜.lbrn2", "棚板（大）-6㎜"),
        (
            "Platte Ø50×3, v1.2 [neu]:*?.lbrn2",
            "Platte-Ø50×3--v1-2--neu----",
        ),
        ("a\u{7f}b\u{85}c\u{a0}d\u{2028}e.lbrn", "a-b-c-d-e"),
        (
            "a\u{200b}b\u{200d}c\u{202e}d\u{2066}e\u{feff}f\u{2010}g.lbrn",
            "a-b-c-d-e-f\u{2010}g",
        ),
        ("a\u{ad}b\u{61c}c\u{180e}d.lbrn", "a-b-c-d"),
    ] {
        let source = [(file.to_owned(), SOURCE.to_owned())];
        let library = Library::import(&source, &Options::default()).unwrap();
        let (_, _, layout) = fixture();
        assert_eq!(
            library.lightburn_filename(&layout, "s0").unwrap(),
            format!("{name}_s0.lbrn2")
        );
    }
}

#[test]
fn source_xml_drives_validation_and_incomplete_or_lossy_exports_are_refused() {
    let (mut library, request, mut layout) = fixture();
    let (original, _) = request.job(&library).unwrap();
    library.parts[0].components.clear();
    library.parts[0].polygon.outer = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let (rederived, _) = request.job(&library).unwrap();
    assert_eq!(
        serde_json::to_value(original).unwrap(),
        serde_json::to_value(rederived).unwrap()
    );
    assert!(
        library
            .export_files(&request, &layout, Some("svg"), None)
            .unwrap_err()
            .to_string()
            .contains("retain its text")
    );
    layout.placements[0].transform.translation = [1000.0, 1000.0];
    assert!(
        library
            .export_files(&request, &layout, None, None)
            .unwrap_err()
            .to_string()
            .contains("independent validation")
    );
    assert!(
        Library::import(
            &[
                ("a.lbrn2".into(), SOURCE.into()),
                ("b.svg".into(), "".into())
            ],
            &Options::default()
        )
        .unwrap_err()
        .to_string()
        .contains("one LightBurn")
    );
    assert!(
        Library::import(
            &[("a.lbrn2".into(), SOURCE.into())],
            &Options {
                layers: Some(vec!["CUT".into()]),
                ..Default::default()
            }
        )
        .unwrap_err()
        .to_string()
        .contains("clear the SVG/DXF")
    );
    library.parts[1].id = library.parts[0].id.clone();
    assert!(
        request
            .job(&library)
            .unwrap_err()
            .to_string()
            .contains("unit mapping")
    );
}

#[test]
fn missing_source_and_mixed_fixed_groups_fail_before_nesting() {
    let (mut library, request, _) = fixture();
    library.lightburn = None;
    assert!(
        request
            .job(&library)
            .unwrap_err()
            .to_string()
            .contains("original LightBurn")
    );
    let source = SOURCE.replacen(
        "Type=\"Rect\" CutIndex=\"0\" W=\"10\"",
        "Type=\"Rect\" CutIndex=\"30\" W=\"10\"",
        1,
    );
    assert!(
        Library::import(&[("mixed.lbrn2".into(), source)], &Options::default())
            .unwrap_err()
            .to_string()
            .contains("group movable artwork separately")
    );
}
