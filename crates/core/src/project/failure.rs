//! What went wrong, for programs that act on it: a code that keeps its meaning,
//! the words a person reads, and the file or part it is about.
use super::*;
use std::{fmt::Display, path::Path};

/// The kind of a failure. A code keeps its meaning; later releases may add others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum FailureCode {
    /// The command or an option is unknown, missing or has a value it cannot take.
    Usage,
    /// `file` is not there or cannot be read.
    CannotRead,
    /// What `file` holds cannot be used: a broken drawing, open outlines, a list
    /// with rows that mean nothing.
    FileRefused,
    /// `part` is larger than every sheet at the angles it may have. `missing` names
    /// all such parts.
    PartTooLarge,
    /// No layout with every part was found.
    PartsMissing,
    /// The time ended before the first complete layout.
    NoLayoutInTime,
    /// The layout breaks a rule of its job.
    LayoutRefused,
    /// `file` is already there, and nothing is ever overwritten.
    AlreadyExists,
    /// `file` cannot be written: a full disk, or a place without permission.
    CannotWrite,
    /// Stopped before there was a layout to keep.
    Stopped,
    /// Anything else that is wrong with the settings or the input.
    Refused,
}

/// Why something failed. As an error of this crate, or as the context of one, it
/// says which of the codes holds.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Failure {
    pub code: FailureCode,
    /// For people. Its wording can change.
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The part's id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    /// With `part_too_large`, `parts_missing` and `no_layout_in_time` of a nest: the
    /// parts that have no place, and why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<Box<Missing>>,
}

/// What a failed command prints where its answer would be, and a failed tool of the
/// MCP server returns.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Failed {
    pub error: Failure,
}

impl Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}

impl Failure {
    pub fn new(code: FailureCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            file: None,
            part: None,
            missing: None,
        }
    }

    pub fn file(code: FailureCode, file: impl Display, message: impl Into<String>) -> Self {
        Self {
            file: Some(file.to_string()),
            ..Self::new(code, message)
        }
    }

    pub fn part(code: FailureCode, part: &str, message: impl Into<String>) -> Self {
        Self {
            part: Some(part.to_owned()),
            ..Self::new(code, message)
        }
    }

    /// What an error of this crate means, with all of its words.
    pub fn of(error: &anyhow::Error) -> Self {
        use crate::control::Interrupted;
        if crate::control::was_stopped(error) {
            return Self::new(FailureCode::Stopped, words(error));
        }
        let mut failure = if let Some(known) = error.downcast_ref::<Self>() {
            known.clone()
        } else if let Some(unplaced) = error.downcast_ref::<NotAllPlaced>() {
            Self::of_unplaced(unplaced)
        } else if let Some(unfit) = error.downcast_ref::<crate::construct::Unfit>() {
            Self::part(FailureCode::PartTooLarge, &unfit.part, "")
        } else {
            Self::new(
                if error.is::<crate::sheets::Incomplete>() {
                    FailureCode::PartsMissing
                } else if error.is::<Interrupted>() {
                    FailureCode::NoLayoutInTime
                } else if error.is::<crate::export::InvalidLayout>() {
                    FailureCode::LayoutRefused
                } else {
                    FailureCode::Refused
                },
                "",
            )
        };
        failure.message = words(error);
        failure
    }

    fn of_unplaced(unplaced: &NotAllPlaced) -> Self {
        let mut missing = unplaced.missing.clone();
        // Its words are this failure's own.
        missing.message.clear();
        let code = match missing.reason {
            MissingReason::TooLarge => FailureCode::PartTooLarge,
            _ if missing.searched && unplaced.result.layout.placements.is_empty() => {
                FailureCode::NoLayoutInTime
            }
            _ => FailureCode::PartsMissing,
        };
        let part = missing.parts.first().map(|part| part.id.clone());
        Self {
            part: part.filter(|_| code == FailureCode::PartTooLarge),
            missing: Some(Box::new(missing)),
            ..Self::new(code, "")
        }
    }

    /// An import that failed. Its words name the drawing, unless there is only one.
    pub fn of_import(error: anyhow::Error, files: &[DrawingFile]) -> Self {
        let message = format!("{error:#}");
        let names = files.iter().map(|file| file.name.as_str());
        let file = match files {
            [file] => Some(file.name.as_str()),
            // The longest, since `lid.svg` is also in `tray-lid.svg`.
            _ => names
                .filter(|name| message.contains(name))
                .max_by_key(|name| name.len()),
        };
        Self {
            file: file.map(str::to_owned),
            ..Self::new(FailureCode::FileRefused, message)
        }
    }
}

/// All the words of an error, but for a cause that only programs ask for.
fn words(error: &anyhow::Error) -> String {
    let told =
        |link: &&(dyn std::error::Error + 'static)| !link.is::<crate::control::Interrupted>();
    let links: Vec<_> = error.chain().filter(told).map(<_>::to_string).collect();
    match links.is_empty() {
        true => error.to_string(),
        false => links.join(": "),
    }
}

/// Read a file whose name in messages is `shown`.
pub fn read_file(path: &Path, shown: impl Display) -> Result<Vec<u8>> {
    std::fs::read(path).with_context(|| {
        let message = format!("cannot read {shown}");
        Failure::file(FailureCode::CannotRead, &shown, message)
    })
}

/// Create a file whole or not at all; never overwrite one.
pub fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    create(path, path, bytes)
}

/// Write to `path` what messages call `shown`.
pub(super) fn create(path: &Path, shown: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::{ErrorKind, Write};
    let new = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path);
    let written = match new {
        Ok(mut file) => file.write_all(bytes).inspect_err(|_| {
            // A full disk: what is there of the file is of no use.
            let _ = std::fs::remove_file(path);
        }),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            return Err(already_exists(shown).into());
        }
        Err(error) => Err(error),
    };
    written.with_context(|| cannot_write(shown))
}

pub(super) fn cannot_write(path: &Path) -> Failure {
    let message = format!("cannot write {}", path.display());
    Failure::file(FailureCode::CannotWrite, path.display(), message)
}

pub(super) fn already_exists(path: &Path) -> Failure {
    let message = format!(
        "{} already exists, and files are never overwritten",
        path.display()
    );
    Failure::file(FailureCode::AlreadyExists, path.display(), message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{Interrupted, StopReason};

    fn json(error: anyhow::Error) -> serde_json::Value {
        serde_json::to_value(Failure::of(&error)).unwrap()
    }

    #[test]
    fn a_failure_has_a_code_all_the_words_and_what_it_is_about() {
        let missing = read_file(Path::new("nowhere/lid.svg"), "lid.svg").unwrap_err();
        let missing = json(missing.context("the first drawing"));
        assert_eq!(missing["code"], "cannot_read");
        assert_eq!(missing["file"], "lid.svg");
        let words = missing["message"].as_str().unwrap();
        assert!(
            words.starts_with("the first drawing: cannot read lid.svg: "),
            "{words}"
        );
        assert!(missing.get("part").is_none());

        let part = "panel".to_owned();
        let large = json(anyhow::Error::from(crate::construct::Unfit { part }).context("no"));
        assert_eq!(
            (&large["code"], &large["part"]),
            (&"part_too_large".into(), &"panel".into())
        );
        let time = |reason| json(anyhow::Error::from(Interrupted(reason)).context("no layout"));
        let late = serde_json::json!({"code": "no_layout_in_time", "message": "no layout"});
        assert_eq!(time(StopReason::Deadline), late);
        assert_eq!(time(StopReason::Cancelled)["code"], "stopped");
        assert_eq!(
            json(anyhow::anyhow!("two margins")),
            serde_json::json!({"code": "refused", "message": "two margins"})
        );
    }

    fn drawing(name: &str, text: &str) -> DrawingFile {
        DrawingFile {
            name: name.into(),
            text: text.into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_failed_import_names_the_drawing_it_is_about() {
        let files = ["lid.svg", "tray-lid.svg", "tray.svg"].map(|n| drawing(n, ""));
        let failed = |words: &str, files| Failure::of_import(anyhow::anyhow!("{words}"), files);
        let named = failed("cannot import tray-lid.svg: no outline", &files);
        assert_eq!(named.file.as_deref(), Some("tray-lid.svg"));
        assert_eq!(named.code, FailureCode::FileRefused);
        assert_eq!(failed("no outline", &files[..1]).file.unwrap(), "lid.svg");
        assert_eq!(failed("two parts have the same id", &files).file, None);
    }

    #[test]
    fn files_of_one_name_keep_their_parts_and_a_copy_asked_for_twice_is_named() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="90mm" height="60mm" viewBox="0 0 90 60"><rect width="90" height="60"/></svg>"#;
        let import = |names: &[&str], copies: &[&str]| {
            let files: Vec<_> = names.iter().map(|n| drawing(n, svg)).collect();
            let copies = copies.iter().map(|id| id.to_string()).collect();
            let options = ImportOptions {
                mirrored_copies: Some(copies),
                ..Default::default()
            };
            let library = Library::import_files(&files, &options);
            let library = library.map_err(|error| Failure::of_import(error, &files).message)?;
            Ok::<_, String>(library.parts.into_iter().map(|p| p.id).collect::<Vec<_>>())
        };
        let same = import(&["lid.svg", "side.svg", "side.svg"], &[]).unwrap();
        assert_eq!(same, ["lid-1", "side-1", "side (2)-1"]);
        let ending = import(&["lid.svg", "lid.SVG"], &[]).unwrap();
        assert_eq!(ending, ["lid.svg-1", "lid.SVG-1"]);
        let twice = import(&["lid.svg", "side.svg"], &["lid-1", "lid-1"]).unwrap_err();
        assert!(
            twice.ends_with("mirrored_copies: lid-1-mirrored is there twice"),
            "{twice}"
        );
    }

    #[test]
    fn a_file_is_never_overwritten_and_the_failure_says_which() {
        let path = std::env::temp_dir().join(format!("nestbolt-new-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        write_new(&path, b"first").unwrap();
        let again = json(write_new(&path, b"second").unwrap_err());
        assert_eq!(again["code"], "already_exists");
        assert_eq!(again["file"], path.display().to_string());
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        std::fs::remove_file(&path).unwrap();
        let nowhere = json(write_new(&path.join("in/a/file"), b"").unwrap_err());
        assert_eq!(nowhere["code"], "cannot_write");
    }
}
