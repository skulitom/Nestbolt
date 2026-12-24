use nestbolt_core::import::{Options, import_dxf};

fn drawing(extra: &str) -> String {
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$HANDSEED\n5\nA1\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nTABLES\n0\nLAYER\n2\nCUT\n62\n7\n0\nENDSEC\n\
         0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\npart\n10\n0\n20\n0\n\
         0\nCIRCLE\n5\nA1\n8\n0\n10\n0\n20\n0\n40\n5\n0\nENDBLK\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n0\nINSERT\n5\nB1\n8\ncut\n2\npart\n10\n10\n20\n10\n\
         0\nINSERT\n5\nB2\n8\nCUT\n2\npart\n10\n30\n20\n10\n{extra}0\nENDSEC\n0\nEOF\n"
    )
}

#[test]
fn block_instances_and_header_seed_are_not_duplicate_handles() {
    let result = import_dxf(&drawing(""), &Options::default()).unwrap();
    assert_eq!(result.parts.len(), 2);
    assert!(
        !result
            .warnings
            .iter()
            .any(|w| w.contains("handle") || w.contains("undefined layer"))
    );
}

#[test]
fn duplicate_handles_and_undefined_annotation_layers_are_reported_without_dropping_parts() {
    let extra = "0\nTEXT\n5\n00a1\n8\nMissingNotes\n1\nannotation\n10\n0\n20\n0\n";
    let result = import_dxf(&drawing(extra), &Options::default()).unwrap();
    assert_eq!(result.parts.len(), 2);
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.contains("duplicate entity handle A1") && w.contains("2 DXF records"))
    );
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.contains("undefined layer \"MissingNotes\"") && w.contains("re-export"))
    );
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.contains("TEXT") && w.contains("ignored"))
    );
}

#[cfg(feature = "search")]
#[test]
fn a_library_puts_undefined_layers_last_and_in_one_line() {
    let line =
        |layer: &str, x: f64| format!("0\nLINE\n8\n{layer}\n10\n{x}\n20\n0\n11\n{x}\n21\n1\n");
    let library = |extra: String| {
        let files = [
            ("a.dxf".to_owned(), drawing(&extra)),
            ("b.dxf".to_owned(), drawing("")),
        ];
        nestbolt_core::project::Library::import(&files, &Options::default()).unwrap()
    };
    let several = library(line("BEND", 90.0) + &line("Notes", 91.0) + &line("Notes", 92.0));
    let last = several.warnings.last().unwrap();
    assert!(
        last.starts_with(
            r#"a.dxf: 2 layers are used but not defined in the drawing: "BEND", "Notes";"#
        ),
        "{last}"
    );
    let about = |w: &&String| w.contains("defined");
    assert_eq!(several.warnings.iter().filter(about).count(), 1);
    assert!(
        several
            .warnings
            .iter()
            .any(|w| w.contains("ignored 1 LINE on layer \"BEND\""))
    );
    // The file's own report still has one entry for each layer.
    let entries = serde_json::to_string(&several.imports[0].report.entries).unwrap();
    assert_eq!(entries.matches("undefined_layer").count(), 2);
    // Many such files share a line.
    let files = ["a", "b", "c"].map(|n| (format!("{n}.dxf"), drawing(&line("BEND", 90.0))));
    let many = nestbolt_core::project::Library::import(&files, &Options::default()).unwrap();
    let last = many.warnings.last().unwrap();
    assert!(
        last.starts_with("3 files use layers that they do not define (a.dxf, b.dxf, c.dxf)"),
        "{last}"
    );
    assert!(!many.warnings.iter().any(|w| w.contains("undefined layer")));
    let one = library(line("BEND", 90.0));
    assert!(
        one.warnings
            .last()
            .unwrap()
            .contains(r#"undefined layer "BEND""#)
    );
}
