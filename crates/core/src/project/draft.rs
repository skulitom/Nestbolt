//! A folder of results that is there complete or not at all.
//!
//! Its files are written to a folder of another name on the same disk, which then
//! takes its place in one step. A failure, a full disk or a cancelled search leaves
//! no folder that looks finished and is not.
use super::failure::{already_exists, cannot_write, create};
use anyhow::{Context, Result, ensure};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU32, Ordering},
    },
};

/// Where results go: a folder that was asked for, or the first free name of
/// `run`, `run-2`, `run-3` and so on.
#[derive(Clone, Debug)]
pub struct Place {
    folder: PathBuf,
    numbered: bool,
}

impl Place {
    /// This folder and no other, new or already there.
    pub fn at(folder: PathBuf) -> Self {
        Self {
            folder,
            numbered: false,
        }
    }

    /// A new folder of this name, with a number behind it if it is taken.
    pub fn new_at(folder: PathBuf) -> Self {
        Self {
            folder,
            numbered: true,
        }
    }

    /// The folder as it stands now. Another program can take a free name before the
    /// results do.
    pub fn folder(&self) -> PathBuf {
        let mut names = self.names();
        names
            .find(|folder| !self.numbered || !folder.exists())
            .expect("a free name")
    }

    fn names(&self) -> impl Iterator<Item = PathBuf> {
        let numbered = |i: u32| {
            let mut name = self.folder.clone().into_os_string();
            name.push(format!("-{i}"));
            PathBuf::from(name)
        };
        std::iter::once(self.folder.clone()).chain((2..).map(numbered))
    }

    /// An empty draft of the folder. Before a long search it tells whether the
    /// results can be written at all.
    pub fn draft(&self) -> Result<Draft> {
        let there = !self.numbered && self.folder.exists();
        ensure!(!there || self.folder.is_dir(), already_exists(&self.folder));
        // Beside the folder, or inside it when it is already there, since only that
        // is sure to be on the same disk.
        let home = match self.folder.parent() {
            _ if there => &self.folder,
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        Draft::new(self.folder(), home)
    }

    /// Put the draft's files in their place, all of them or none, and return the
    /// folder. A folder that is already there keeps its files: none is replaced.
    pub fn publish(&self, draft: Draft) -> Result<PathBuf> {
        // Held so that `discard_drafts` does not empty the folder on its way.
        let mut open = drafts();
        ensure!(!open.closed, "the program is ending");
        let folder = if self.numbered {
            draft.move_to_free(self.names())?
        } else {
            draft.move_to(&self.folder)?;
            self.folder.clone()
        };
        open.drafts.retain(|open| open.path != draft.path);
        Ok(folder)
    }
}

/// The drafts of this program, which its end must not leave behind.
struct Drafts {
    drafts: Vec<Open>,
    closed: bool,
}

struct Open {
    path: PathBuf,
    /// Folders made on the way to it, the deepest first.
    made: Vec<PathBuf>,
}

impl Open {
    fn remove(self) {
        // A file that is being written can turn up behind the first pass.
        for _ in 0..10 {
            if fs::remove_dir_all(&self.path).is_ok() || !self.path.exists() {
                break;
            }
        }
        for folder in &self.made {
            // Not one that holds something else by now.
            let _ = fs::remove_dir(folder);
        }
    }
}

static DRAFTS: Mutex<Drafts> = Mutex::new(Drafts {
    drafts: vec![],
    closed: false,
});

fn drafts() -> MutexGuard<'static, Drafts> {
    DRAFTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Remove every draft, also of a thread that is still writing, and allow no new
/// one: for a program that ends at once.
pub fn discard_drafts() {
    let mut open = drafts();
    open.closed = true;
    open.drafts.drain(..).for_each(Open::remove);
}

/// Results that are not in their place yet. Dropped, they are gone.
#[derive(Debug)]
pub struct Draft {
    path: PathBuf,
    /// The folder it is for, as messages name it.
    folder: PathBuf,
}

impl Draft {
    fn new(folder: PathBuf, home: &Path) -> Result<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let made: Vec<_> = home
            .ancestors()
            .take_while(|folder| !folder.as_os_str().is_empty() && !folder.exists())
            .map(Path::to_path_buf)
            .collect();
        let mut open = drafts();
        ensure!(!open.closed, "the program is ending");
        fs::create_dir_all(home).with_context(|| cannot_write(home))?;
        loop {
            let n = COUNT.fetch_add(1, Ordering::Relaxed);
            let path = home.join(format!(".nestbolt-unfinished-{}-{n}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => {
                    open.drafts.push(Open {
                        path: path.clone(),
                        made,
                    });
                    return Ok(Self { path, folder });
                }
                // Left by an earlier program with the same number.
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error).with_context(|| cannot_write(home)),
            }
        }
    }

    /// Write a new file of the folder.
    pub fn write(&self, name: &str, bytes: &[u8]) -> Result<()> {
        create(&self.path.join(name), &self.folder.join(name), bytes)
    }

    fn move_to_free(&self, names: impl Iterator<Item = PathBuf>) -> Result<PathBuf> {
        for folder in names {
            if folder.exists() || (rename(&self.path, &folder).is_err() && folder.exists()) {
                // Taken, perhaps by another program just now.
                continue;
            }
            if self.path.exists() {
                self.move_to(&folder)?;
            }
            return Ok(folder);
        }
        unreachable!("the names never end")
    }

    fn move_to(&self, folder: &Path) -> Result<()> {
        let new = !folder.exists();
        if new && rename(&self.path, folder).is_ok() {
            return Ok(());
        }
        let cannot = || cannot_write(folder);
        let mut files: Vec<_> = fs::read_dir(&self.path)
            .and_then(|entries| entries.map(|e| e.map(|e| e.file_name())).collect())
            .with_context(cannot)?;
        // The report goes last: whoever waits for it finds the rest there.
        files.sort_by_key(|name: &std::ffi::OsString| (name == "report.json", name.clone()));
        if let Some(taken) = files.iter().map(|f| folder.join(f)).find(|f| f.exists()) {
            return Err(already_exists(&taken).into());
        }
        fs::create_dir_all(folder).with_context(cannot)?;
        for (i, name) in files.iter().enumerate() {
            let (from, to) = (self.path.join(name), folder.join(name));
            // A copy where moving is refused.
            let moved = fs::rename(&from, &to).or_else(|_| fs::copy(&from, &to).map(|_| ()));
            if let Err(error) = moved {
                for name in &files[..=i] {
                    let _ = fs::remove_file(folder.join(name));
                }
                if new {
                    let _ = fs::remove_dir(folder);
                }
                return Err(error).with_context(cannot);
            }
        }
        let _ = fs::remove_dir_all(&self.path);
        Ok(())
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        let mut open = drafts();
        // Unless it has gone to its place.
        if let Some(at) = open.drafts.iter().position(|open| open.path == self.path) {
            open.drafts.swap_remove(at).remove();
        }
    }
}

/// Windows refuses to rename a folder while a virus scanner reads the files just
/// written to it, usually for a moment.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let tries = if cfg!(windows) { 20 } else { 1 };
    let mut last = Ok(());
    for i in 0..tries {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        last = fs::rename(from, to);
        if last.is_ok() || to.exists() {
            break;
        }
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Failure, FailureCode};

    fn home(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("nestbolt-draft-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn draft_of(place: &Place, files: &[&str]) -> Draft {
        let draft = place.draft().unwrap();
        for name in files {
            draft.write(name, name.as_bytes()).unwrap();
        }
        draft
    }

    #[test]
    fn a_folder_appears_whole_and_a_dropped_one_leaves_nothing() {
        let home = home("whole");
        let place = Place::at(home.join("deep/er/run"));
        let draft = draft_of(&place, &["a.svg"]);
        assert!(!place.folder().exists());
        let twice = draft.write("a.svg", b"").unwrap_err().to_string();
        assert!(twice.contains("run/a.svg") || twice.contains("run\\a.svg"));
        drop(draft);
        assert!(names(&home).is_empty(), "{:?}", names(&home));
        let folder = place
            .publish(draft_of(&place, &["a.svg", "report.json"]))
            .unwrap();
        assert_eq!(folder, home.join("deep/er/run"));
        assert_eq!(names(&folder), ["a.svg", "report.json"]);
        assert_eq!(names(&home.join("deep/er")), ["run"]);
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_folder_that_is_there_gets_every_file_or_none_and_keeps_its_own() {
        let home = home("kept");
        fs::write(home.join("notes.txt"), "mine").unwrap();
        let place = Place::at(home.clone());
        let taken = place.publish(draft_of(&place, &["layout.json", "notes.txt"]));
        let error = taken.unwrap_err().to_string();
        assert!(error.contains("notes.txt already exists"), "{error}");
        assert_eq!(names(&home), ["notes.txt"]);
        assert_eq!(fs::read_to_string(home.join("notes.txt")).unwrap(), "mine");
        place.publish(draft_of(&place, &["layout.json"])).unwrap();
        assert_eq!(names(&home), ["layout.json", "notes.txt"]);
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_file_in_place_of_the_folder_is_refused_before_anything_is_written() {
        let home = home("file");
        fs::write(home.join("run"), "mine").unwrap();
        let error = Place::at(home.join("run")).draft().unwrap_err();
        assert_eq!(Failure::of(&error).code, FailureCode::AlreadyExists);
        assert_eq!(names(&home), ["run"]);
        // A name that can take a number does.
        let place = Place::new_at(home.join("run"));
        assert_eq!(
            place.publish(draft_of(&place, &["a"])).unwrap(),
            home.join("run-2")
        );
        // The next is written beside the runs that are there, not in one of them.
        let draft = Place::new_at(home.join("run-2")).draft().unwrap();
        assert_eq!(names(&home.join("run-2")), ["a"]);
        drop(draft);
        assert_eq!(names(&home), ["run", "run-2"]);
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn runs_of_one_name_that_end_together_get_a_folder_each() {
        let home = home("two");
        let place = Place::new_at(home.join("run"));
        let drafts: Vec<_> = ["a", "b", "c"].map(|f| draft_of(&place, &[f])).into();
        assert_eq!(place.folder(), home.join("run"));
        let found: Vec<_> = drafts
            .into_iter()
            .map(|draft| place.publish(draft).unwrap())
            .collect();
        assert_eq!(names(&home), ["run", "run-2", "run-3"]);
        for (folder, file) in found.iter().zip(["a", "b", "c"]) {
            assert_eq!(names(folder), [file]);
        }
        fs::remove_dir_all(home).unwrap();
    }
}
