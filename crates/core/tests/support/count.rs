//! No part may be missing without a word: what a run folder holds against what was drawn. For the tests of the
//! command line and of the MCP server.
use std::{fs, path::Path};

use nestbolt_core::{
    import::Options,
    project::{Library, Request},
};
use nestbolt_validator::job::{Layout, Mode};

/// The outlines of a sheet, each as its number of holes and its area in mm².
type Outlines = Vec<(usize, f64)>;

fn sorted(mut outlines: Outlines) -> Outlines {
    outlines.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    outlines
}

/// Whether a sentence names this part, and not one whose id only starts with this one.
fn names(summary: &str, id: &str) -> bool {
    let ends = |rest: &str| !rest.starts_with(|c: char| c.is_ascii_digit() || c == '-');
    summary
        .match_indices(id)
        .any(|(at, _)| ends(&summary[at + id.len()..]))
}

/// - Each of the `drawn` outlines is a part of the library, or `summary` counts it as skipped with its file.
/// - Each part has the copies that `request` asks for, or `summary` names it. A fill mode may place fewer.
/// - The files of every sheet hold the outlines of the copies on it, no more and no fewer.
pub fn expect_counted(
    folder: &Path,
    library: &Library,
    request: &Request,
    drawn: usize,
    summary: &str,
) {
    let mut missing = drawn - library.parts.len();
    for skipped in library.skipped_at_import() {
        let s = if skipped.parts == 1 { "" } else { "s" };
        let words = format!("{} part{s} of {}", skipped.parts, skipped.file);
        assert!(summary.contains(&words), "no {words:?} in {summary}");
        missing -= skipped.parts;
    }
    assert_eq!(missing, 0, "drawn, and neither a part nor skipped");

    let text = fs::read_to_string(folder.join("layout.json")).unwrap();
    let layout: Layout = serde_json::from_str(&text).unwrap();
    for part in &library.parts {
        let asked = match request.parts.iter().find(|p| p.id == part.id) {
            Some(wanted) => wanted.quantity as usize,
            None => usize::from(request.parts.is_empty()),
        };
        let placed = (layout.placements.iter())
            .filter(|p| p.part_id == part.id)
            .count();
        assert!(placed <= asked, "{placed} of {asked} {}", part.id);
        assert!(
            placed == asked || request.mode != Mode::All,
            "{placed} of {asked} {}",
            part.id
        );
        assert!(
            placed > 0 || names(summary, &part.id),
            "{} is not named in {summary}",
            part.id
        );
    }

    let cut = Options {
        layers: Some(vec!["CUT".into()]),
        ..Default::default()
    };
    assert!(!layout.sheets.is_empty());
    for sheet in &layout.sheets {
        let on_it = layout.placements.iter().filter(|p| p.sheet_id == sheet.id);
        let placed = on_it.map(|p| {
            let part = library.parts.iter().find(|part| part.id == p.part_id);
            let part = part.unwrap();
            (part.holes.len(), part.area_mm2)
        });
        let placed = sorted(placed.collect());
        for ending in ["svg", "dxf"] {
            let name = format!("{}.{ending}", sheet.id);
            let text = fs::read_to_string(folder.join(&name)).unwrap();
            let file = Library::import(&[(name.clone(), text)], &cut).unwrap();
            let in_file = file.parts.iter().map(|p| (p.holes.len(), p.area_mm2));
            let in_file = sorted(in_file.collect());
            let same = placed.len() == in_file.len()
                && (placed.iter().zip(&in_file))
                    .all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() < 1e-3 * a.1);
            assert!(same, "{name} holds {in_file:?}, not {placed:?}");
        }
    }
}
