//! For someone who starts the program without a command: what it is, where the
//! app with a window is, and what to type. Drawings without a command lead to two
//! questions, since that is also what dropping them on the program's icon gives.
use std::{
    ffi::OsString,
    io::{BufRead, Write},
    path::{Path, PathBuf},
};

use anyhow::Result;
use nestbolt_core::project::{Place, is_list};

use crate::{
    app,
    quick::{ImportArgs, sheet},
};

/// Where the app is without this program.
pub const WEBSITE: &str = "https://skulitom.github.io/Nestbolt/";

/// How this program is called here, as a hint has to write it.
pub fn program() -> String {
    if cfg!(windows) {
        // PowerShell gives the full path, and runs a program of the current folder
        // only when told that it is there.
        let program = std::env::current_exe().ok();
        let folder = program.as_deref().and_then(Path::parent);
        return match folder.is_some() && folder == std::env::current_dir().ok().as_deref() {
            true => r".\nestbolt.exe".into(),
            false => "nestbolt".into(),
        };
    }
    let typed = std::env::args_os().next().unwrap_or_default();
    match typed.to_string_lossy() {
        typed if typed.contains('/') => quoted(&typed),
        _ => "nestbolt".into(),
    }
}

/// A word as it is typed in a terminal.
fn quoted(word: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || r"-_./\:=,+@~".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        word.into()
    } else if cfg!(windows) {
        format!("\"{word}\"")
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// For `nestbolt` and nothing else.
pub fn hello() -> String {
    let program = program();
    let app = match app::inside() {
        Ok(Some(_)) => format!(
            "The app opens in your browser, needs no internet, and keeps your drawings on\n\
             this computer:\n\n    {program} app\n\n\
             The same app is on the web at {WEBSITE}"
        ),
        _ => format!(
            "This is its command-line tool. The app with a window runs in your browser, with\n\
             nothing to install, and your drawings stay on this computer:\n\n    {WEBSITE}"
        ),
    };
    format!(
        "Nestbolt arranges parts on sheets for laser, CNC and other cutting.\n\n{app}\n\n\
         To use the command line, give it a drawing and the size of your sheet in mm:\n\n    \
         {program} nest drawing.dxf --sheet 600x400\n\n\
         {program} --help lists every command."
    )
}

/// Whether Enter was pressed. At the end of the input the window is going away.
pub fn wait(to: &str) -> bool {
    println!("\nPress Enter to {to}.");
    matches!(std::io::stdin().read_line(&mut String::new()), Ok(1..))
}

/// The files of a command line that starts with one, where a command belongs.
pub fn files(args: &[OsString]) -> Vec<PathBuf> {
    let words = args.iter().skip(1);
    let files = words.take_while(|a| !a.to_string_lossy().starts_with('-'));
    let files: Vec<_> = files.map(PathBuf::from).collect();
    match files.first() {
        Some(first) if first.exists() => files,
        _ => vec![],
    }
}

/// The command that a line of `files` lacks.
pub fn missing_command(args: &[OsString]) -> String {
    let words: Vec<_> = args.iter().skip(1).map(|a| a.to_string_lossy()).collect();
    let mut command = format!("{} nest", program());
    for word in &words {
        command += " ";
        command += &quoted(word);
    }
    if !(words.iter()).any(|w| w.starts_with("--sheet") || w.starts_with("--request")) {
        command += " --sheet 600x400";
    }
    format!(
        "A command comes before the names of files. To nest them, with the size of your\n\
         sheet in mm:\n\n    {command}"
    )
}

/// Ask for what a nest of `files` needs, and return it as a command. Its folder is
/// beside the first of them, since a program started from its icon can stand in a folder
/// of the system. `None` at the end of the input.
pub fn ask(
    files: &[PathBuf],
    mut input: impl BufRead,
    mut output: impl Write,
) -> Result<Option<Vec<OsString>>> {
    // First, so that nobody answers questions about a file that cannot be used.
    let library = ImportArgs::default().import(files)?;
    let largest = library.parts.iter().map(|p| {
        let [x0, y0, x1, y1] = p.bounds_mm;
        (x1 - x0, y1 - y0)
    });
    let largest = largest.max_by(|a, b| (a.0 * a.1).total_cmp(&(b.0 * b.1)));
    let (width, height) = largest.unwrap_or_default();
    writeln!(
        output,
        "Nestbolt found {} part{}; the largest is {width:.1} × {height:.1} mm.",
        library.parts.len(),
        if library.parts.len() == 1 { "" } else { "s" },
    )?;
    let mut answer = |question: &str, wrong: &dyn Fn(&str) -> Option<String>| {
        loop {
            write!(output, "{question} ")?;
            output.flush()?;
            let mut line = String::new();
            if input.read_line(&mut line)? == 0 {
                return anyhow::Ok(None);
            }
            match wrong(line.trim()) {
                None => return Ok(Some(line.trim().to_owned())),
                Some(why) => writeln!(output, "{why}")?,
            }
        }
    };
    let size = "The size of your sheet in mm, such as 600x400, or in inches, such as 24x12in:";
    let Some(sheet) = answer(size, &|text| sheet(text).err())? else {
        return Ok(None);
    };
    let listed = |path: &PathBuf| {
        let name = path.file_name().and_then(|n| n.to_str());
        name.is_some_and(is_list)
    };
    // A parts list says how many of each.
    let copies = if files.iter().any(listed) {
        None
    } else {
        let number = |text: &str| match text.parse::<u32>() {
            Ok(1..) => None,
            _ if text.is_empty() => None,
            _ => Some(format!("{text:?} is not a number of copies such as 4")),
        };
        let Some(copies) = answer("How many of each part? Enter alone is one:", &number)? else {
            return Ok(None);
        };
        Some(copies).filter(|copies| !copies.is_empty())
    };
    let name = files[0].file_stem().unwrap_or_default().to_string_lossy();
    let folder = Place::new_at(files[0].with_file_name(format!("{name}-nested"))).folder();
    let mut nest: Vec<OsString> = vec!["nestbolt".into(), "nest".into()];
    nest.extend(files.iter().map(OsString::from));
    nest.extend(["--sheet".into(), sheet.into()]);
    nest.extend(
        copies
            .into_iter()
            .flat_map(|n| ["--quantity".into(), n.into()]),
    );
    nest.extend(["--out-dir".into(), folder.into()]);
    Ok(Some(nest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use std::fs;

    #[test]
    fn drawings_without_a_command_lead_to_two_questions_and_a_folder_beside_them() {
        let dir = std::env::temp_dir().join(format!("nestbolt-dropped-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let example = include_str!("../../../examples/parts.svg");
        fs::write(dir.join("my parts.svg"), example).unwrap();
        fs::write(dir.join("order.csv"), "name,quantity\nframe,2\n").unwrap();
        let asked = |files: &[&str], typed: &str| {
            let files: Vec<_> = files.iter().map(|f| dir.join(f)).collect();
            let mut said = vec![];
            let nest = ask(&files, typed.as_bytes(), &mut said).unwrap();
            if let Some(nest) = &nest {
                crate::Cli::try_parse_from(nest).unwrap();
                let run = nest.last().unwrap();
                assert_eq!(Path::new(run).parent(), Some(dir.as_path()));
            }
            let words = nest.unwrap_or_default().into_iter();
            let words: Vec<_> = words
                .map(|w| Path::new(&w).file_name().unwrap().to_str().unwrap().into())
                .collect::<Vec<String>>();
            (words.join("|"), String::from_utf8(said).unwrap())
        };
        let (nest, said) = asked(&["my parts.svg"], "big\n 600x400 \r\n\n");
        assert_eq!(
            nest,
            "nestbolt|nest|my parts.svg|--sheet|600x400|--out-dir|my parts-nested"
        );
        assert!(said.starts_with("Nestbolt found 4 parts; the largest is "));
        assert!(said.contains(r#""big" is not a sheet size such as 600x400"#));
        fs::create_dir(dir.join("my parts-nested")).unwrap();
        let (nest, said) = asked(&["my parts.svg"], "24x12in\nmany\n0\n3\n");
        assert_eq!(
            nest,
            "nestbolt|nest|my parts.svg|--sheet|24x12in|--quantity|3|--out-dir|my parts-nested-2"
        );
        assert!(said.contains(r#""0" is not a number of copies"#), "{said}");
        // The list says how many of each.
        let (nest, _) = asked(&["order.csv", "my parts.svg"], "600x400\n");
        assert_eq!(
            nest,
            "nestbolt|nest|order.csv|my parts.svg|--sheet|600x400|--out-dir|order-nested"
        );
        // Its window was closed before the last answer.
        assert_eq!(asked(&["my parts.svg"], "600x400\n").0, "");
        // What cannot be read is refused before any question.
        assert!(ask(&[dir.join("gone.svg")], &b""[..], vec![]).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_hint_can_be_typed_as_it_is() {
        assert_eq!(quoted("lid_x4.dxf"), "lid_x4.dxf");
        let spaced = quoted("my lid.dxf");
        assert!(["'my lid.dxf'", "\"my lid.dxf\""].contains(&spaced.as_str()));
        #[cfg(unix)]
        assert_eq!(quoted("Ann's $5 lid"), r"'Ann'\''s $5 lid'");
    }
}
