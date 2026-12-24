//! Names for drawings that are read together. Two files called part.dxf in two
//! folders are two drawings: each gets a name of its own, and its parts are
//! called after that.
use std::{
    collections::HashSet,
    path::{Component, Path},
};

use serde::{Deserialize, Serialize};

use super::{ImportOptions, Library, LibraryPart};

/// One drawing to import.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DrawingFile {
    /// Its name in messages, sources and reports, such as `bracket.svg`.
    pub name: String,
    /// Its content as text, from `decode_drawing`.
    pub text: String,
    /// Its parts are called `<stem>-<n>`: the name without its ending, unless
    /// other files share that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stem: Option<String>,
    /// The file's own name, if `name` has a number to tell it from another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given_name: Option<String>,
    /// A factor on its size, in place of `scale` in the options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    /// Its layers to cut, in place of `layers` in the options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layers: Option<Vec<String>>,
}

impl DrawingFile {
    /// The options for this drawing: its own in place of those for all.
    pub fn options(&self, shared: &ImportOptions) -> ImportOptions {
        ImportOptions {
            scale: self.scale.or(shared.scale),
            layers: self.layers.clone().or_else(|| shared.layers.clone()),
            ..shared.clone()
        }
    }
}

/// What a drawing is called among others, to be put into its [`DrawingFile`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileName {
    pub name: String,
    pub stem: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given_name: Option<String>,
}

/// The names that a job already uses.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TakenNames {
    /// Its drawings, by `file` in the library's `imports`.
    pub files: Vec<String>,
    /// The ids of its parts and sheet outlines.
    pub ids: Vec<String>,
}

/// The last part of a name with folders.
pub(super) fn own_name(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

/// A name without its ending: `a/part.dxf` is `a/part`.
fn without_ending(name: &str) -> &str {
    let own = own_name(name);
    let stem = Path::new(own).file_stem().and_then(|s| s.to_str());
    &name[..name.len() - own.len() + stem.unwrap_or(own).len()]
}

/// `part (2).dxf`, or the first such name that is `free`.
fn numbered(name: &str, free: impl Fn(&str) -> bool) -> String {
    let (stem, ending) = name.split_at(without_ending(name).len());
    (2..)
        .map(|n| format!("{stem} ({n}){ending}"))
        .find(|name| free(name))
        .expect("a free number")
}

/// The number of a part, or of its mirror image, in an id with this stem.
pub(super) fn number_of(id: &str, stem: &str) -> Option<usize> {
    let number = id.strip_prefix(stem)?.strip_prefix('-')?;
    let number = number.strip_suffix("-mirrored").unwrap_or(number);
    let digits = number.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| number.parse().ok()).flatten()
}

/// Whether an id belongs to the parts or sheets of a drawing with this stem.
fn named_after(id: &str, stem: &str) -> bool {
    let sheet = id.replacen("-sheet-", "-", 1);
    number_of(id, stem).or(number_of(&sheet, stem)).is_some()
}

/// What to call each of these files, by their paths, so that every name and every
/// part id means one file. A name that is unique stays as it is. Otherwise it gets
/// as many of its folders as tell it from the others, and a number if they do not.
/// Files that share only their stem, as bracket.svg and bracket.dxf do, keep their
/// names and have parts such as `bracket.svg-1`.
pub fn name_files<P: AsRef<Path>>(paths: &[P], taken: &TakenNames) -> Vec<FileName> {
    let folders: Vec<Vec<String>> = (paths.iter())
        .map(|path| {
            let names = path.as_ref().components().filter_map(|c| match c {
                Component::CurDir | Component::RootDir => None,
                c => Some(c.as_os_str().to_string_lossy().into_owned()),
            });
            let mut names: Vec<_> = names.collect();
            // A source is `<file>#<element>`, so folders go without that sign.
            for folder in names.iter_mut().rev().skip(1) {
                *folder = folder.replace(['#', '/'], "");
            }
            names
        })
        .collect();
    let last = |i: usize, depth: usize| {
        let names = &folders[i];
        names[names.len().saturating_sub(depth)..].join("/")
    };
    let others = |i: usize| (0..paths.len()).filter(move |&j| j != i);
    let deepest = folders.iter().map(Vec::len).max().unwrap_or(0);
    let mut used: HashSet<String> = taken.files.iter().cloned().collect();
    let mut names = vec![];
    for i in 0..paths.len() {
        let own = last(i, 1);
        let told = (1..=deepest)
            .map(|depth| (depth, last(i, depth)))
            .find(|(depth, name)| {
                !used.contains(name) && others(i).all(|j| last(j, *depth) != *name)
            });
        let name = match told {
            Some((_, name)) => name,
            None if !used.contains(&own) => own.clone(),
            None => numbered(&own, |name| {
                !used.contains(name) && others(i).all(|j| last(j, 1) != name)
            }),
        };
        used.insert(name.clone());
        let given_name = (own_name(&name) != own).then_some(own);
        names.push((name, given_name));
    }
    let shown: Vec<&str> = names.iter().map(|(name, _)| name.as_str()).collect();
    let stems = stems(&shown, taken);
    std::iter::zip(names, stems)
        .map(|((name, given_name), stem)| FileName {
            name,
            stem,
            given_name,
        })
        .collect()
}

/// What the part ids of each drawing begin with: its name without the ending if
/// no other has that, else with it, else with its folders.
fn stems(names: &[&str], taken: &TakenNames) -> Vec<String> {
    let forms = |name: &str| {
        let own = own_name(name);
        [without_ending(own), own, without_ending(name), name].map(str::to_owned)
    };
    let own: Vec<_> = names.iter().map(|name| forms(name)).collect();
    let present: Vec<_> = taken.files.iter().map(|name| forms(name)).collect();
    let mut used = HashSet::new();
    (0..names.len())
        .map(|i| {
            let free = |stem: &str| {
                !used.contains(stem) && !taken.ids.iter().any(|id| named_after(id, stem))
            };
            let shared = |level: usize| {
                let others = own.iter().enumerate().filter(|(j, _)| *j != i);
                let mut others = others.map(|(_, forms)| forms).chain(&present);
                others.any(|forms| forms[level] == own[i][level])
            };
            let mut levels = (0..4).filter(|&level| !shared(level));
            let plain = &own[i][0];
            let stem = match levels.find(|&level| free(&own[i][level])) {
                Some(level) => own[i][level].clone(),
                None if free(plain) => plain.clone(),
                None => (2..)
                    .map(|n| format!("{plain} ({n})"))
                    .find(|stem| free(stem))
                    .expect("a free number"),
            };
            used.insert(stem.clone());
            stem
        })
        .collect()
}

/// What the files of an import are called: by the names they were given, with a
/// number for a name that an earlier one has.
pub(super) fn told_apart(files: &[DrawingFile]) -> Vec<FileName> {
    let given: HashSet<&str> = files.iter().map(|f| f.name.as_str()).collect();
    let mut used = HashSet::new();
    let mut names = vec![];
    for file in files {
        let (mut name, mut given_name) = (file.name.clone(), file.given_name.clone());
        if used.contains(&name) {
            name = numbered(&name, |name| !used.contains(name) && !given.contains(name));
            given_name.get_or_insert_with(|| own_name(&file.name).to_owned());
        }
        used.insert(name.clone());
        names.push((name, given_name));
    }
    // Those with a stem of their own are as taken as the ids of a job are.
    let mut taken = TakenNames::default();
    for (file, (name, _)) in std::iter::zip(files, &names) {
        if let Some(stem) = &file.stem {
            taken.files.push(name.clone());
            taken.ids.push(format!("{stem}-1"));
        }
    }
    let untold: Vec<_> = std::iter::zip(files, &names)
        .filter(|(file, _)| file.stem.is_none())
        .map(|(_, (name, _))| name.as_str())
        .collect();
    let mut stems = stems(&untold, &taken).into_iter();
    let stems: Vec<_> = (files.iter())
        .map(|f| {
            f.stem
                .clone()
                .unwrap_or_else(|| stems.next().expect("one each"))
        })
        .collect();
    std::iter::zip(names, stems)
        .map(|((name, given_name), stem)| FileName {
            name,
            stem,
            given_name,
        })
        .collect()
}

/// The stem that a drawing has when it is the only one of its name.
pub(super) fn plain_stem(name: &str) -> &str {
    without_ending(own_name(name))
}

impl Library {
    /// The drawing that a part comes from, as its report names it.
    pub fn file_of<'a>(&'a self, part: &'a LibraryPart) -> &'a str {
        self.file_in(&part.source)
    }

    /// The file in a source `<file>#<element>`. A name may have that sign too.
    pub(super) fn file_in<'a>(&'a self, source: &'a str) -> &'a str {
        let of = |file: &&str| {
            let rest = source.strip_prefix(*file);
            rest.is_some_and(|rest| rest.starts_with('#'))
        };
        (self.imports.iter().map(|f| f.file.as_str()))
            .filter(of)
            .max_by_key(|file| file.len())
            .or_else(|| source.split('#').next())
            .unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(paths: &[&str]) -> Vec<(String, String)> {
        name_files(paths, &TakenNames::default())
            .into_iter()
            .map(|f| (f.name, f.stem))
            .collect()
    }

    fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
        let owned = |(a, b): &(&str, &str)| (a.to_string(), b.to_string());
        expected.iter().map(owned).collect()
    }

    #[test]
    fn a_unique_name_stays_as_it_is_whatever_its_folder() {
        assert_eq!(
            named(&["jobs/7/part.dxf", "/home/me/frame x4.svg", "v1.2 lid.dxf"]),
            pairs(&[
                ("part.dxf", "part"),
                ("frame x4.svg", "frame x4"),
                ("v1.2 lid.dxf", "v1.2 lid")
            ])
        );
    }

    #[test]
    fn files_that_share_a_stem_are_told_apart_by_ending_then_folder_then_number() {
        assert_eq!(
            named(&["bracket.svg", "x/bracket.dxf"]),
            pairs(&[
                ("bracket.svg", "bracket.svg"),
                ("bracket.dxf", "bracket.dxf")
            ])
        );
        assert_eq!(
            named(&["a/part.dxf", "b/part.dxf", "part.svg", "c/lid.dxf"]),
            pairs(&[
                ("a/part.dxf", "a/part"),
                ("b/part.dxf", "b/part"),
                ("part.svg", "part.svg"),
                ("lid.dxf", "lid")
            ])
        );
        // Only as many folders as it takes, and none for the one that has none.
        assert_eq!(
            named(&["x/a/part.dxf", "y/a/part.dxf", "x/b/part.dxf", "part.dxf"]),
            pairs(&[
                ("x/a/part.dxf", "x/a/part"),
                ("y/a/part.dxf", "y/a/part"),
                ("b/part.dxf", "b/part"),
                ("part.dxf", "part")
            ])
        );
        // The browser gives names without folders.
        let files = name_files(
            &["part.dxf", "part.dxf", "part (2).dxf", "part.dxf"],
            &TakenNames::default(),
        );
        let names: Vec<_> = files.iter().map(|f| (&*f.name, &*f.stem)).collect();
        assert_eq!(
            names,
            [
                ("part.dxf", "part"),
                ("part (3).dxf", "part (3)"),
                ("part (2).dxf", "part (2)"),
                ("part (4).dxf", "part (4)")
            ]
        );
        assert_eq!(files[1].given_name.as_deref(), Some("part.dxf"));
        assert_eq!(files[2].given_name, None);
    }

    #[test]
    fn a_folder_keeps_the_sign_that_ends_a_file_name_out_of_it() {
        assert_eq!(
            named(&["Job #7/part.dxf", "Job #8/part.dxf"]),
            pairs(&[
                ("Job 7/part.dxf", "Job 7/part"),
                ("Job 8/part.dxf", "Job 8/part")
            ])
        );
    }

    #[test]
    fn new_files_avoid_the_names_and_ids_of_a_job() {
        let taken = TakenNames {
            files: vec!["part.dxf".into(), "bracket.dxf".into(), "lid.svg".into()],
            ids: [
                "part-1",
                "bracket-12",
                "lid-sheet-1",
                "door-1-mirrored",
                "side-a",
            ]
            .map(str::to_owned)
            .to_vec(),
        };
        let called = |path: &str| {
            let file = name_files(&[path], &taken).remove(0);
            (file.name, file.stem)
        };
        let own = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(called("part.dxf"), own("part (2).dxf", "part (2)"));
        assert_eq!(called("b/part.dxf"), own("b/part.dxf", "b/part"));
        assert_eq!(called("bracket.svg"), own("bracket.svg", "bracket.svg"));
        assert_eq!(called("lid.dxf"), own("lid.dxf", "lid.dxf"));
        assert_eq!(called("door.svg"), own("door.svg", "door.svg"));
        // Ends in no number, so it is no part of a file called side.
        assert_eq!(called("side.svg"), own("side.svg", "side"));
    }

    #[test]
    fn an_import_numbers_files_given_with_one_name() {
        let file = |name: &str, stem: Option<&str>| DrawingFile {
            name: name.into(),
            stem: stem.map(str::to_owned),
            ..Default::default()
        };
        let told = told_apart(&[
            file("a.svg", None),
            file("a.svg", None),
            file("sub/b.svg", None),
            file("b.dxf", Some("b")),
        ]);
        let names: Vec<_> = told.iter().map(|f| (&*f.name, &*f.stem)).collect();
        assert_eq!(
            names,
            [
                ("a.svg", "a"),
                ("a (2).svg", "a (2)"),
                ("sub/b.svg", "b.svg"),
                ("b.dxf", "b")
            ]
        );
        assert_eq!(told[1].given_name.as_deref(), Some("a.svg"));
    }
}
