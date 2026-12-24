//! What to call each part: one number and one name, the same in the files, on
//! paper and on the screen.
use std::collections::HashMap;

use super::*;
use crate::import::naming::{given_id, tidy};

/// The number and the name of a part, for labels, the job sheet and reports.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct PartName {
    /// Its id in the library and in layouts.
    pub id: String,
    /// Its place in the request's `parts`, from 1. Without any there, its place
    /// among the parts that the library gives.
    pub number: u32,
    /// The request's name for it, or its file's if it is alone in there, or the
    /// drawing's own, or its id. No two parts have the same.
    pub name: String,
}

/// A name for a sentence, which a very long one would drown.
pub(super) fn brief(name: &str) -> String {
    match name.char_indices().nth(60) {
        Some((end, _)) => format!("{}…", name[..end].trim_end()),
        None => name.to_owned(),
    }
}

impl PartName {
    /// Its number and name for a sentence.
    pub(super) fn in_words(&self) -> String {
        format!("{} {}", self.number, brief(&self.name))
    }
}

/// What a part can be called, from the best name to one that no other has.
struct Choice {
    id: String,
    /// The request names it.
    asked: bool,
    /// The second name is the first with the file's in front.
    with_file: bool,
    names: Vec<String>,
    at: usize,
}

impl Choice {
    fn name(&self) -> &str {
        &self.names[self.at]
    }
}

/// A source's file and what follows it: an element, or a layer and a kind.
pub(super) fn file_and_element(source: &str) -> (&str, &str) {
    source.rsplit_once('#').unwrap_or((source, ""))
}

/// What the source of a mirror image adds to its original's.
const MIRRORED: &str = " (mirrored)";

impl Library {
    /// The number and the name of every part that `request` lists, a quantity of 0
    /// included; without a list, of the parts that the library gives.
    pub fn names(&self, request: &Request) -> Vec<PartName> {
        let listed: Vec<(String, Option<String>)> = if request.parts.is_empty() {
            (self.wanted(request).into_iter())
                .map(|p| (p.id, p.name))
                .collect()
        } else {
            (request.parts.iter())
                .map(|p| (p.id.clone(), p.name.clone()))
                .collect()
        };
        let by_id: HashMap<&str, &LibraryPart> =
            self.parts.iter().map(|p| (p.id.as_str(), p)).collect();
        // A mirror image is drawn once, and the drawing of a leftover is stock.
        let mut in_file = HashMap::<&str, u32>::new();
        for part in &self.parts {
            if !part.source.ends_with(MIRRORED) && self.same_as_sheet(part).is_none() {
                *in_file.entry(file_and_element(&part.source).0).or_default() += 1;
            }
        }
        let alone = |part: &LibraryPart| {
            let source = part.source.strip_suffix(MIRRORED).unwrap_or(&part.source);
            let others = in_file.get(file_and_element(source).0).copied();
            others.unwrap_or(0) == u32::from(self.same_as_sheet(part).is_none())
        };
        let mut choices: Vec<Choice> = (listed.into_iter())
            .map(|(id, asked)| {
                let asked = asked.map(|n| tidy(&n)).filter(|n| !n.is_empty());
                let part = by_id.get(id.as_str()).map(|p| (*p, alone(p)));
                choice(id, asked, part)
            })
            .collect();
        tell_apart(&mut choices);
        (choices.into_iter().zip(1..))
            .map(|(c, number)| PartName {
                name: c.name().to_owned(),
                id: c.id,
                number,
            })
            .collect()
    }
}

/// The names for a part of the library, which may be alone in its file.
fn choice(id: String, asked: Option<String>, part: Option<(&LibraryPart, bool)>) -> Choice {
    let (mut own, mut stem) = (None, None);
    if let Some((part, alone)) = part {
        let original = part.source.strip_suffix(MIRRORED);
        let (file, element) = file_and_element(original.unwrap_or(&part.source));
        // The row of a parts list is the part's id, whatever the list is called.
        if !is_list(file) {
            stem = (std::path::Path::new(file).file_stem())
                .map(|s| tidy(&s.to_string_lossy()))
                .filter(|s| !s.is_empty());
            // A DXF source has a layer and a kind there, which are no name.
            let svg = file.to_ascii_lowercase().ends_with(".svg");
            let drawn = || {
                (part.name.as_deref().map(tidy))
                    .filter(|n| !n.is_empty())
                    .or_else(|| svg.then(|| given_id(element)).flatten())
            };
            let found = if alone { stem.clone() } else { drawn() };
            own = found.map(|n| match original {
                Some(_) => format!("{n}{MIRRORED}"),
                None => n,
            });
        }
    }
    let (asked, own) = (asked.is_some(), asked.or(own));
    let (mut names, mut with_file) = (vec![], false);
    if let Some(own) = own.filter(|own| *own != id) {
        names.push(own.clone());
        if let Some(stem) = stem.filter(|s| !own.starts_with(s.as_str())) {
            names.push(format!("{stem}: {own}"));
            with_file = true;
        }
        names.push(format!("{own} ({id})"));
    }
    names.push(
        Some(tidy(&id))
            .filter(|n| !n.is_empty())
            .unwrap_or("part".into()),
    );
    Choice {
        id,
        asked,
        with_file,
        names,
        at: 0,
    }
}

/// Where parts share a name, put their file's in front of it, and where that does
/// not help either, let the id tell them apart. A name that the request gives to
/// only one of them stays.
fn tell_apart(choices: &mut [Choice]) {
    loop {
        let mut same = std::collections::BTreeMap::<String, Vec<usize>>::new();
        for (i, c) in choices.iter().enumerate() {
            same.entry(c.name().to_lowercase()).or_default().push(i);
        }
        let mut changed = false;
        for mut group in same.into_values().filter(|g| g.len() > 1) {
            let asked = group.iter().filter(|&&i| choices[i].asked).count();
            group.retain(|&i| choices[i].at + 1 < choices[i].names.len());
            for keep in [
                &(|c: &Choice| asked == 1 && !c.asked) as &dyn Fn(&Choice) -> bool,
                &|c: &Choice| c.at == 0 && c.with_file,
            ] {
                if group.iter().any(|&i| keep(&choices[i])) {
                    group.retain(|&i| keep(&choices[i]));
                }
            }
            changed |= !group.is_empty();
            for i in group {
                choices[i].at += 1;
            }
        }
        if !changed {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(files: &[(&str, &str)]) -> Library {
        let files: Vec<_> = (files.iter())
            .map(|(name, shapes)| {
                let svg = format!(
                    r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="900mm" height="100mm" viewBox="0 0 900 100"><g fill="none" stroke="#000">{shapes}</g></svg>"##
                );
                ((*name).to_owned(), svg)
            })
            .collect();
        Library::import(&files, &ImportOptions::default()).unwrap()
    }

    fn request(parts: serde_json::Value) -> Request {
        serde_json::from_value(serde_json::json!({
            "parts": parts, "sheets": [{"width_mm": 1000, "height_mm": 1000}]
        }))
        .unwrap()
    }

    fn names(library: &Library, parts: serde_json::Value) -> Vec<(u32, String)> {
        (library.names(&request(parts)).into_iter())
            .map(|n| (n.number, n.name))
            .collect()
    }

    fn expect(names: &[(u32, String)], wanted: &[(u32, &str)]) {
        let names: Vec<_> = names.iter().map(|(n, name)| (*n, name.as_str())).collect();
        assert_eq!(names, wanted);
    }

    const TWO: &str = r#"<rect id="front" width="50" height="50"/><rect id="path8" x="60" width="50" height="50"/>"#;

    #[test]
    fn a_part_is_called_after_its_file_its_drawing_or_its_id() {
        let library = library(&[
            (
                "BR-101_rev2.svg",
                r#"<rect id="rect5" width="10" height="10"/>"#,
            ),
            ("box.svg", TWO),
        ]);
        let all = [(1, "BR-101_rev2"), (2, "front"), (3, "box-2")];
        expect(&names(&library, serde_json::json!([])), &all);
        // The number is the place in the request, where a part may also have a name.
        let asked = serde_json::json!([
            {"id": "box-2", "name": " Lid
        (oak) "}, {"id": "box-1", "quantity": 0},
            {"id": "BR-101_rev2-1", "name": " "}
        ]);
        let some = [(1, "Lid (oak)"), (2, "front"), (3, "BR-101_rev2")];
        expect(&names(&library, asked), &some);
    }

    #[test]
    fn parts_of_one_name_are_told_apart() {
        let library = library(&[
            ("a.svg", TWO),
            ("b.svg", TWO),
            (
                "c.svg",
                r#"<rect id="lid" width="50" height="50"/><rect id="Lid" x="60" width="50" height="50"/>"#,
            ),
            ("front.svg", r#"<rect width="50" height="50"/>"#),
        ]);
        let all = [
            (1, "a: front"),
            (2, "a-2"),
            (3, "b: front"),
            (4, "b-2"),
            (5, "lid (c-1)"),
            (6, "Lid (c-2)"),
            (7, "front"),
        ];
        expect(&names(&library, serde_json::json!([])), &all);
        // What the request says stays, unless it says the same twice.
        let asked = serde_json::json!([
            {"id": "a-1"}, {"id": "a-2", "name": "Front"}, {"id": "b-1", "name": "Emma"},
            {"id": "b-2", "name": "Emma"}, {"id": "c-1", "name": "c-2"}, {"id": "c-2"}
        ]);
        let some = [
            (1, "a: front"),
            (2, "Front"),
            (3, "Emma (b-1)"),
            (4, "Emma (b-2)"),
            (5, "c-2"),
            (6, "Lid"),
        ];
        expect(&names(&library, asked), &some);
    }

    #[test]
    fn a_name_is_never_that_of_another_parts_id() {
        let library = library(&[("a.svg", TWO)]);
        let asked = serde_json::json!([{"id": "a-1", "name": "a-2"}, {"id": "a-2"}]);
        expect(&names(&library, asked), &[(1, "a-2 (a-1)"), (2, "a-2")]);
    }
}
