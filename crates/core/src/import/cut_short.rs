//! Drawings that stop before their end: a broken download, a full memory stick.
//! What came after is lost, and nothing else in the file says so.
use std::collections::HashMap;

use anyhow::{Context, Result, bail, ensure};

use super::diagnostics::counted;
use super::{Diagnostics, Entity, ImportEntry};

const AGAIN: &str = "Copy or download it again, or save it again from the drawing program";

/// Pairs of group code and value from an ASCII DXF, up to its end.
pub(super) struct Groups<'a> {
    pub pairs: Vec<(i32, &'a str)>,
    /// Whether it ends as every DXF should, with EOF.
    ended: bool,
    /// Whether it stops within a line or between a code and its value.
    torn: bool,
}

/// Whatever follows EOF is not read: old programs pad their files.
pub(super) fn groups(text: &str) -> Result<Groups<'_>> {
    let mut read = Groups {
        pairs: Vec::with_capacity(text.len() / 12),
        ended: false,
        torn: !text.ends_with(['\n', '\r']),
    };
    let mut lines = text.lines().map(str::trim);
    while let Some(first) = lines.next() {
        let value = lines.next();
        if value.is_none() && first.is_empty() {
            break;
        }
        let code: i32 = match first.parse() {
            Ok(code) => code,
            Err(_) if read.pairs.is_empty() => bail!(
                "this is no DXF drawing, whatever its name says: a DXF begins with a number on a line of its own. Save it from the drawing program as DXF"
            ),
            // The number itself is cut off, such as "-" of "-3".
            Err(_) if value.is_none() => {
                read.torn = true;
                break;
            }
            Err(error) => {
                return Err(error).with_context(|| format!("invalid DXF group code {first:?}"));
            }
        };
        match value {
            Some("EOF") if code == 0 => {
                read.ended = true;
                break;
            }
            Some(value) => read.pairs.push((code, value)),
            None => read.torn = true,
        }
    }
    Ok(read)
}

/// The sections of a DXF by name, and whether each has its end.
pub(super) type Sections<'a> = HashMap<&'a str, (Vec<(i32, &'a str)>, bool)>;

pub(super) fn sections<'a>(pairs: &[(i32, &'a str)]) -> Sections<'a> {
    let mut found = Sections::new();
    let mut i = 0;
    while i + 1 < pairs.len() {
        if pairs[i] == (0, "SECTION") && pairs[i + 1].0 == 2 {
            let begin = i + 2;
            let end = (begin..pairs.len()).find(|&j| pairs[j] == (0, "ENDSEC"));
            let until = end.unwrap_or(pairs.len());
            let body = (pairs[begin..until].to_vec(), end.is_some());
            found.insert(pairs[i + 1].1, body);
            i = until + 1;
        } else {
            i += 1;
        }
    }
    found
}

/// Whether the last entity of a file that stops there has all it needs. Values
/// that a file may leave out count only where the rest of it shows they belong.
fn whole(last: &Entity) -> bool {
    let has = |codes: &[i32]| codes.iter().all(|&c| last.get(c).is_some());
    let count = |code: i32| last.codes.iter().filter(|c| c.0 == code).count();
    let stated = |code: i32| last.get(code).map_or(0, |n| n.max(0.0) as usize);
    match last.kind {
        "LINE" => has(&[10, 20, 11, 21]),
        "CIRCLE" => has(&[10, 20, 40]),
        "ARC" => has(&[10, 20, 40, 50, 51]),
        "ELLIPSE" => has(&[10, 20, 11, 21, 40, 41, 42]),
        "INSERT" => last.text(2).is_some() && has(&[10, 20]),
        "LWPOLYLINE" => {
            // A bulge follows its corner: every corner but the last has one.
            let bulges = count(42);
            count(10) == count(20)
                && count(10) >= stated(90).max(1)
                && (bulges == 0 || bulges + 1 != count(10))
        }
        "SPLINE" => {
            let controls = count(10);
            controls + count(11) > 0
                && controls == count(20)
                && count(11) == count(21)
                && count(40) >= stated(72)
                && controls >= stated(73)
                && count(11) >= stated(74)
                && (count(41) == 0 || count(41) == controls)
        }
        // SEQEND ends it.
        "POLYLINE" | "VERTEX" => false,
        _ => true,
    }
}

/// Refuse a DXF that stops before its shapes do or within one of them, and warn
/// of one that only lacks its proper end. `entities` are those of its section.
pub(super) fn check(
    groups: &Groups,
    sections: &Sections,
    entities: &[Entity],
    warnings: &mut Diagnostics,
) -> Result<()> {
    if groups.ended {
        return Ok(());
    }
    let closed = sections.get("ENTITIES").map(|(_, closed)| *closed);
    let begun = sections.is_empty() || !entities.is_empty() || closed == Some(true);
    ensure!(
        begun,
        "the file is cut short: it stops before the shapes of the drawing begin. {AGAIN}"
    );
    if closed == Some(true) {
        warnings.push(
            ImportEntry::EndMissing {
                shapes_complete: true,
            },
            "the end of the file is missing, but none of its shapes: all of them are read. Copy or save it again if another program refuses it".into(),
        );
    }
    if closed != Some(false) {
        return Ok(());
    }
    let count = entities.len();
    let torn = groups.torn || entities.last().is_some_and(|last| !whole(last));
    let place = match count {
        0 | 1 => "its first shape".to_owned(),
        2 => "a shape, after 1 whole one".to_owned(),
        n => format!("a shape, after {} whole ones", n - 1),
    };
    ensure!(
        !torn,
        "the file is cut short: it stops in the middle of {place}. {AGAIN}"
    );
    warnings.push(
        ImportEntry::EndMissing {
            shapes_complete: false,
        },
        format!(
            "the file stops before its proper end, after {}: if there were more, they are missing. Check that every part and hole is there. {AGAIN}",
            counted(count, "shape")
        ),
    );
    Ok(())
}

/// Whether an SVG that cannot be read stops before its end.
pub(super) fn svg(text: &str) -> bool {
    let last = text.rsplit_once("</").map(|(_, last)| last.trim_end());
    let closed = last
        .and_then(|last| last.strip_suffix('>'))
        .is_some_and(|name| name.trim_end().rsplit(':').next() == Some("svg"));
    text.contains("<svg") && !closed
}

pub(super) fn svg_message() -> String {
    format!("invalid SVG/XML: the file is cut short, it stops before its closing </svg>. {AGAIN}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::{Options, dxf_entities, import_dxf, import_svg};

    /// A drawing with one shape of each kind that is read, the last of them last.
    fn drawing(last: &str) -> String {
        format!(
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
             0\nCIRCLE\n8\n0\n10\n0\n20\n0\n40\n10\n{last}0\nENDSEC\n0\nEOF\n"
        )
    }

    const SHAPES: [&str; 7] = [
        "0\nLINE\n8\n0\n10\n30\n20\n0\n30\n0\n11\n40\n21\n0\n31\n0\n",
        "0\nARC\n8\n0\n10\n30\n20\n0\n30\n0\n40\n5\n50\n0\n51\n180\n",
        "0\nELLIPSE\n8\n0\n10\n50\n20\n0\n11\n5\n21\n0\n40\n0.5\n41\n0\n42\n6.283185307179586\n",
        "0\nLWPOLYLINE\n8\n0\n90\n3\n70\n1\n10\n30\n20\n0\n42\n0\n10\n40\n20\n0\n42\n0.5\n10\n40\n20\n10\n42\n0.3\n",
        "0\nSPLINE\n8\n0\n70\n8\n71\n1\n72\n4\n73\n2\n74\n0\n40\n0\n40\n0\n40\n1\n40\n1\n10\n30\n20\n0\n10\n40\n20\n5\n",
        "0\nPOLYLINE\n8\n0\n70\n1\n0\nVERTEX\n10\n30\n20\n0\n0\nVERTEX\n10\n40\n20\n0\n0\nVERTEX\n10\n40\n20\n10\n0\nSEQEND\n",
        "0\nINSERT\n8\n0\n2\nA\n10\n30\n20\n0\n",
    ];

    fn read(text: &str) -> Result<Vec<ImportEntry>> {
        let groups = groups(text)?;
        let sections = sections(&groups.pairs);
        let entities = dxf_entities(sections.get("ENTITIES").map_or(&[], |s| &s.0));
        let mut warnings = Diagnostics::default();
        check(&groups, &sections, &entities, &mut warnings)?;
        Ok(warnings.entries)
    }

    /// However a drawing is cut, its loss is told: the shapes that are whole are
    /// the same as in the whole file, or it is refused.
    #[test]
    fn a_dxf_cut_anywhere_is_refused_or_says_so() {
        for shape in SHAPES {
            let text = drawing(shape);
            assert_eq!(read(&text).unwrap(), [], "{shape:?}");
            let shapes = |text: &str| {
                let groups = groups(text).unwrap();
                let entities = sections(&groups.pairs)["ENTITIES"].0.clone();
                dxf_entities(&entities)
                    .iter()
                    .map(|e| format!("{} {:?}", e.kind, e.codes))
                    .collect::<Vec<_>>()
            };
            let all = shapes(&text);
            let mut warned = 0;
            // The line break after EOF is no loss.
            for cut in text.find("ENTITIES").unwrap() + 9..text.len() - 1 {
                // Whatever is wrong with it, that it is cut short is what is said.
                if let Err(error) = import_dxf(&text[..cut], &Options::default()) {
                    let error = format!("{error:#}");
                    assert!(
                        error.contains("cut short"),
                        "{shape:?} cut at {cut}: {error}"
                    );
                }
                let Ok(entries) = read(&text[..cut]) else {
                    continue;
                };
                let [ImportEntry::EndMissing { shapes_complete }] = entries[..] else {
                    panic!("{shape:?} cut at {cut}: {entries:?}");
                };
                warned += 1;
                let some = shapes(&text[..cut]);
                // The last one may lack values that say nothing here, such as its Z.
                for (some, all) in some.iter().zip(&all).take(some.len().max(1) - 1) {
                    assert_eq!(some, all, "{cut}");
                }
                assert!(!shapes_complete || some == all, "{shape:?} cut at {cut}");
            }
            assert!(warned > 0, "{shape:?}");
        }
    }

    #[test]
    fn a_shape_that_breaks_off_is_refused_and_one_that_is_whole_is_read() {
        let text = drawing(SHAPES[3]);
        let at = |what: &str| text.find(what).unwrap();
        // Within the last corner, before its bulge, and within a number.
        for cut in [at("20\n10\n42"), at("42\n0.3"), at("0.3") + 2] {
            let error = import_dxf(&text[..cut], &Options::default()).unwrap_err();
            let error = format!("{error:#}");
            assert!(error.contains("cut short"), "{error}");
            assert!(error.contains("after 1 whole one."), "{error}");
        }
        let import = import_dxf(&text[..at("0.3") + 4], &Options::default()).unwrap();
        assert_eq!(import.parts.len(), 2);
        assert!(import.warnings[0].contains("stops before its proper end, after 2 shapes"));
        assert_eq!(
            import.report.entries[0],
            ImportEntry::EndMissing {
                shapes_complete: false
            }
        );
    }

    #[test]
    fn complete_files_with_untidy_endings_are_read_without_a_word() {
        let text = drawing(SHAPES[0]);
        let head = text.strip_suffix("0\nENDSEC\n0\nEOF\n").unwrap();
        for ending in [
            "0\nENDSEC\n0\nEOF",
            "0\nENDSEC\n0\nEOF\n\n\n",
            "0\nENDSEC\n  0\nEOF\n\u{1a}",
            "0\nENDSEC\n0\nEOF\nsaved by some program\n",
            "0\nEOF\n",
        ] {
            assert_eq!(read(&format!("{head}{ending}")).unwrap(), [], "{ending:?}");
        }
        for ending in ["0\nENDSEC\n", "0\nENDSEC", "0\nENDSEC\n0\nEO"] {
            let entries = read(&format!("{head}{ending}")).unwrap();
            let end = ImportEntry::EndMissing {
                shapes_complete: true,
            };
            assert_eq!(entries, [end], "{ending:?}");
        }
    }

    #[test]
    fn a_cut_short_svg_says_so_and_a_faulty_one_does_not() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="90mm" viewBox="0 0 90 60"><rect width="90" height="60"/><g><circle cx="9" cy="9" r="3"/></g></svg>"#;
        for cut in svg.find("viewBox").unwrap()..svg.len() {
            let error = import_svg(&svg[..cut], &Options::default()).unwrap_err();
            assert!(format!("{error:#}").contains("cut short"), "{cut}");
        }
        let faulty = svg.replace("</g>", "</a>");
        let error = import_svg(&faulty, &Options::default()).unwrap_err();
        let error = format!("{error:#}");
        assert!(error.contains("check its XML syntax"), "{error}");
        assert!(!error.contains("cut short"), "{error}");
    }
}
