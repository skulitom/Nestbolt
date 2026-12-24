//! Nesting with nobody watching: the exit code and one JSON object tell a script
//! what happened, a search that is stopped keeps its best layout, and a run folder
//! is there whole or not at all.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

use serde_json::Value;

/// A short search that a busy computer finishes too.
const SHORT: &str = "--repeatable --seconds 1 --time-limit 200";

const CUT_FILES: [&str; 2] = ["sheet-0.dxf", "sheet-0.svg"];
const RECORDS: [&str; 7] = [
    "job-sheet.html",
    "job.json",
    "layout.json",
    "library.json",
    "parts.csv",
    "report.json",
    "request.json",
];

/// A new folder with the example drawing, a drawing without a scale that has a note
/// beside its outline, a broken one, and one with an open outline.
fn folder() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "nestbolt-unattended-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("orders")).unwrap();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/parts.svg");
    fs::copy(example, dir.join("parts.svg")).unwrap();
    let outline = |last: f64, closed: u8| {
        let corners = [(0.0, 0.0), (100.0, 0.0), (100.0, 80.0), (0.0, last)];
        let corners = corners.map(|(x, y)| format!("10\n{x}\n20\n{y}\n")).concat();
        format!(
            "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\nPLATE\n90\n4\n70\n{closed}\n{corners}\
             0\nTEXT\n8\nNOTES\n10\n5\n20\n5\n40\n3\n1\n2 mm steel\n0\nENDSEC\n0\nEOF\n"
        )
    };
    fs::write(dir.join("orders/plate.dxf"), outline(80.0, 1)).unwrap();
    fs::write(dir.join("orders/open.dxf"), outline(0.4, 0)).unwrap();
    fs::write(dir.join("broken.svg"), "<svg").unwrap();
    dir
}

fn command(dir: &Path, args: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nestbolt"));
    command
        .args(args.split_whitespace())
        .current_dir(dir)
        .env("RAYON_NUM_THREADS", "1");
    command
}

fn nestbolt(dir: &Path, args: &str) -> Output {
    command(dir, args).output().unwrap()
}

fn words(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// The names in a folder, hidden ones too.
fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn json(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap_or_else(|e| panic!("{e}: {}", words(bytes)))
}

/// The failure in the JSON on standard output, which must say what the words on standard
/// error say: its code, and the file or part it is about.
fn failure(out: &Output) -> (String, String) {
    let error = &json(&out.stdout)["error"];
    let said = words(&out.stderr);
    let message = error["message"].as_str().unwrap();
    assert!(said.contains(message), "{said:?} lacks {message:?}");
    let about = error["file"].as_str().or(error["part"].as_str());
    (
        error["code"].as_str().unwrap().into(),
        about.unwrap_or_default().replace('\\', "/"),
    )
}

#[test]
fn a_script_learns_what_failed_and_which_file_or_part_it_was() {
    let dir = folder();
    fs::create_dir(dir.join("taken")).unwrap();
    fs::write(dir.join("taken/layout.json"), "{}").unwrap();
    fs::write(dir.join("order.csv"), "name,quantity\nframe,2\nlid,1\n").unwrap();
    let before = names(&dir);
    let cases = [
        // What is wrong with the input.
        ("nest gone.svg --sheet 600x400", "cannot_read", "gone.svg"),
        ("nest orders --sheet 600x400", "cannot_read", "orders"),
        (
            "nest orders/plate.dxf broken.svg --sheet 600x400",
            "file_refused",
            "broken.svg",
        ),
        (
            "nest parts.svg orders/open.dxf --sheet 600x400",
            "file_refused",
            "orders/open.dxf",
        ),
        (
            "nest parts.svg order.csv --sheet 600x400",
            "file_refused",
            "order.csv",
        ),
        (
            "nest --library order.csv --sheet 600x400",
            "file_refused",
            "order.csv",
        ),
        (
            "nest parts.svg --request parts.svg",
            "file_refused",
            "parts.svg",
        ),
        (
            "nest parts.svg --sheet 600x400 --out-dir taken",
            "already_exists",
            "taken/layout.json",
        ),
        (
            "nest parts.svg --sheet 600x400 --out-dir order.csv",
            "already_exists",
            "order.csv",
        ),
        (
            "nest parts.svg --sheet 600x400 --quantity lid=2",
            "refused",
            "lid",
        ),
        (
            "import parts.svg --output broken.svg",
            "already_exists",
            "broken.svg",
        ),
        ("quote taken", "cannot_read", "taken"),
        ("validate orders", "cannot_read", "orders"),
        ("export orders --out-dir again", "cannot_read", "orders"),
    ];
    for (args, code, about) in cases {
        let out = nestbolt(&dir, args);
        assert_eq!(out.status.code(), Some(1), "{args}");
        assert_eq!(failure(&out), (code.into(), about.into()), "{args}");
        let said = words(&out.stderr);
        assert!(said.contains("Error: "), "{args}");
        // None of them after a search, whose time would be lost.
        assert!(!said.contains("elapsed_seconds"), "{args}: {said}");
        assert_eq!(names(&dir), before, "{args}");
    }
    let large = nestbolt(&dir, "nest parts.svg --sheet 60x40 --quantity parts-1=1");
    assert!(!large.status.success());
    assert_eq!(failure(&large), ("part_too_large".into(), "parts-1".into()));

    // A wrong command line is another kind of failure: the script itself has to change.
    for args in [
        "nest parts.svg --sheet 600,400",
        "nest parts.svg --shet 600x400",
        "nest parts.svg",
        "quote",
    ] {
        let out = nestbolt(&dir, args);
        assert_eq!(out.status.code(), Some(2), "{args}");
        let (code, about) = failure(&out);
        assert_eq!((code.as_str(), about.as_str()), ("usage", ""), "{args}");
    }
    assert_eq!(names(&dir), before);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_finished_run_is_checked_by_its_folder_and_refused_when_it_was_changed() {
    let dir = folder();
    let out = nestbolt(
        &dir,
        &format!("nest parts.svg --sheet 600x400 {SHORT} --out-dir run"),
    );
    assert_eq!(out.status.code(), Some(0), "{}", words(&out.stderr));
    let report = json(&out.stdout);
    assert_eq!(
        json(&fs::read(dir.join("run/report.json")).unwrap()),
        report
    );
    assert!(report.get("stopped").is_none() && report.get("warnings").is_none());
    assert_eq!(names(&dir.join("run")), [&RECORDS[..], &CUT_FILES].concat());

    let checked = nestbolt(&dir, "validate run");
    assert_eq!(checked.status.code(), Some(0));
    assert_eq!(json(&checked.stdout)["valid"], true);
    // Its parts stay where they are while a second copy of each is nested around them.
    let more =
        format!("nest parts.svg --sheet 600x400 --quantity 2 --keep run {SHORT} --out-dir more");
    let out = nestbolt(&dir, &more);
    assert_eq!(out.status.code(), Some(0), "{}", words(&out.stderr));
    let placed = |run: &str| {
        let layout = json(&fs::read(dir.join(run).join("layout.json")).unwrap());
        layout["placements"].as_array().unwrap().len()
    };
    assert_eq!((placed("run"), placed("more")), (4, 8));

    let layout = dir.join("run/layout.json");
    let mut changed = json(&fs::read(&layout).unwrap());
    changed["placements"][1] = changed["placements"][0].clone();
    fs::write(&layout, changed.to_string()).unwrap();
    // The report is the answer, not a failure of the command.
    let checked = nestbolt(&dir, "validate run");
    assert_eq!(checked.status.code(), Some(1));
    assert_eq!(json(&checked.stdout)["valid"], false);
    for args in ["export run --out-dir again", "offcut run", "quote run"] {
        let out = nestbolt(&dir, args);
        assert_eq!(out.status.code(), Some(1), "{args}");
        assert_eq!(failure(&out).0, "layout_refused", "{args}");
    }
    assert!(!dir.join("again").exists() && !dir.join("run/offcuts").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_report_repeats_every_doubt_of_the_import() {
    let dir = folder();
    fs::write(dir.join("order.csv"), "name,quantity\nplate,3\nlid,1\n").unwrap();
    let check = |run: &str| {
        let report = json(&fs::read(dir.join(run).join("report.json")).unwrap());
        let said = report["warnings"].as_array().unwrap().clone();
        for (file, about) in [
            ("plate.dxf", "no drawing units"),
            ("plate.dxf", "NOTES"),
            ("order.csv", "LEFT OUT line 3"),
        ] {
            let found = (said.iter())
                .any(|w| w["file"] == file && w["message"].as_str().unwrap().contains(about));
            assert!(found, "{run}: no {about:?} about {file} in {said:?}");
        }
    };
    let drawings = "orders/plate.dxf order.csv --skip-rows";
    let sheet = &format!("--sheet 600x400 {SHORT} --out-dir");
    let out = nestbolt(&dir, &format!("nest {drawings} {sheet} drawings"));
    assert_eq!(out.status.code(), Some(0), "{}", words(&out.stderr));
    check("drawings");
    // The same a week later, from the library alone.
    let out = nestbolt(&dir, &format!("import {drawings} --output library.json"));
    assert_eq!(out.status.code(), Some(0), "{}", words(&out.stderr));
    let out = nestbolt(
        &dir,
        &format!("nest --library library.json {sheet} library"),
    );
    assert_eq!(out.status.code(), Some(0), "{}", words(&out.stderr));
    check("library");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn without_a_command_it_says_what_it_is_and_what_to_type() {
    let dir = folder();
    let out = nestbolt(&dir, "");
    let said = words(&out.stderr);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(
        said.contains("https://skulitom.github.io/Nestbolt/"),
        "{said}"
    );
    assert!(
        said.contains("nestbolt nest drawing.dxf --sheet 600x400\n"),
        "{said}"
    );
    assert!(said.lines().count() < 15, "{said}");

    let out = nestbolt(&dir, "parts.svg orders/plate.dxf --spacing 2");
    let said = words(&out.stderr);
    assert_eq!(out.status.code(), Some(2));
    let line = said.lines().last().unwrap();
    let (_, typed) = line.split_once("nestbolt nest ").unwrap();
    assert_eq!(
        typed,
        "parts.svg orders/plate.dxf --spacing 2 --sheet 600x400"
    );
    let out = nestbolt(&dir, &format!("nest {typed} {SHORT} --out-dir run"));
    assert_eq!(out.status.code(), Some(0), "{}", words(&out.stderr));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_first_command_in_the_download_works_as_it_is_printed() {
    let mcpb = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mcpb");
    if !mcpb.exists() {
        // The source archive of a release leaves the packaging out.
        return;
    }
    for note in ["START-HERE.txt", "START-HERE.unix.txt"] {
        let dir = folder();
        fs::rename(dir.join("parts.svg"), dir.join("example.svg")).unwrap();
        let text = fs::read_to_string(mcpb.join(note)).unwrap();
        let printed = text.lines().find_map(|l| l.split_once(" nest "));
        let args = printed.unwrap().1.replace("--seconds 10", SHORT);
        assert!(args.contains(SHORT), "{note}: {args}");
        let out = nestbolt(&dir, &format!("nest {args}"));
        assert_eq!(out.status.code(), Some(0), "{}", words(&out.stderr));
        let nested = names(&dir.join("example-nested"));
        for file in CUT_FILES {
            assert!(text.contains(file) && nested.contains(&file.to_owned()));
        }
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn help_lists_the_exit_codes() {
    let said = words(&nestbolt(&std::env::temp_dir(), "--help").stdout);
    let codes = said.split_once("Exit codes:").unwrap().1;
    for code in ["0", "1", "2", "3", "4", "130"] {
        let line = format!("\n  {code} ");
        assert!(codes.contains(&line), "{code}: {codes}");
    }
}

#[cfg(unix)]
mod stopped {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read},
        process::{Child, Stdio},
        thread::sleep,
        time::{Duration, Instant},
    };

    /// Far more than these nests need to stop, and far less than they were given.
    const PATIENCE: Duration = Duration::from_secs(120);

    fn started(dir: &Path, args: &str) -> Child {
        command(dir, &format!("nest parts.svg --seconds 300 {args}"))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }

    fn signal(nest: &Child, name: &str) {
        let pid = nest.id().to_string();
        let sent = Command::new("kill").args([name, &pid]).status().unwrap();
        assert!(sent.success(), "kill {name} {pid}");
    }

    /// The end of the program, which must come long before that of its time.
    fn end(nest: &mut Child) -> Option<i32> {
        let asked = Instant::now();
        loop {
            if let Some(status) = nest.try_wait().unwrap() {
                return status.code();
            }
            if asked.elapsed() > PATIENCE {
                nest.kill().unwrap();
                panic!("still running");
            }
            sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_stopped_nest_writes_its_best_layout_like_any_other() {
        for name in ["-INT", "-TERM"] {
            let dir = folder();
            let mut nest = started(&dir, "--sheet 600x400 --quantity 40 --out-dir run");
            let mut said = BufReader::new(nest.stderr.take().unwrap());
            let mut line = String::new();
            said.read_line(&mut line).unwrap();
            let first = json(line.as_bytes());
            assert!(first["sheets"].as_u64().unwrap() > 0, "{line}");
            // Nothing is there before the end, not even an empty folder.
            assert!(!dir.join("run").exists());
            signal(&nest, name);
            let mut rest = String::new();
            said.read_to_string(&mut rest).unwrap();
            let mut answer = vec![];
            (nest.stdout.take().unwrap())
                .read_to_end(&mut answer)
                .unwrap();
            assert_eq!(end(&mut nest), Some(4), "{rest}");

            assert!(rest.contains(r#"{"stage":"stopping"}"#), "{rest}");
            let last = json(rest.lines().last().unwrap().as_bytes());
            let summary = last["summary"].as_str().unwrap();
            assert!(summary.starts_with("Stopped after "), "{summary}");
            assert!(summary.contains(" of 300 s. All "), "{summary}");
            let report = json(&answer);
            assert_eq!(report["stopped"], true);
            assert_eq!(report["repeatable"], false);
            assert_eq!(report["validation"]["valid"], true);
            assert_eq!(
                json(&fs::read(dir.join("run/report.json")).unwrap()),
                report
            );
            let mut whole = RECORDS.map(String::from).to_vec();
            whole.extend(
                (report["files"].as_array().unwrap().iter()).map(|f| f.as_str().unwrap().into()),
            );
            whole.sort();
            assert_eq!(names(&dir.join("run")), whole);
            let checked = nestbolt(&dir, "validate run");
            assert_eq!(checked.status.code(), Some(0), "{}", words(&checked.stderr));
            assert_eq!(names(&dir), ["broken.svg", "orders", "parts.svg", "run"]);
            fs::remove_dir_all(dir).unwrap();
        }
    }

    /// Whether the program looks after Ctrl+C itself by now. Only Linux tells.
    #[cfg(target_os = "linux")]
    fn listens(nest: &Child) -> bool {
        let status = fs::read_to_string(format!("/proc/{}/status", nest.id())).unwrap();
        let caught = status.lines().find_map(|l| l.strip_prefix("SigCgt:"));
        let caught = u64::from_str_radix(caught.unwrap().trim(), 16).unwrap();
        // SIGINT is 2, and the first signal has the lowest bit.
        caught & 0b10 != 0
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_nest_stopped_before_its_first_layout_says_that_nothing_was_written() {
        let dir = folder();
        fs::write(
            dir.join("bar.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="30mm" viewBox="0 0 60 30"><rect width="60" height="30"/></svg>"#,
        )
        .unwrap();
        // Five of these cover 90% of the sheet, and only four have a place.
        let tight = "--sheet 100x100x1 --margin 0 --spacing 0 --quantity 5";
        let stopped = |more: &str| {
            let nest = format!("nest bar.svg --seconds 300 {tight} --out-dir run {more}");
            let nest = command(&dir, &nest)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn();
            let mut nest = nest.unwrap();
            while !listens(&nest) {
                sleep(Duration::from_millis(5));
            }
            sleep(Duration::from_millis(1000));
            signal(&nest, "-INT");
            (end(&mut nest), nest.wait_with_output().unwrap())
        };
        let (code, out) = stopped("");
        assert_eq!(code, Some(130), "{}", words(&out.stderr));
        assert_eq!(failure(&out), ("stopped".into(), String::new()));
        let said = words(&out.stderr);
        assert!(
            said.contains("nothing was written") && !said.contains("Error"),
            "{said}"
        );
        assert_eq!(
            names(&dir),
            ["bar.svg", "broken.svg", "orders", "parts.svg"]
        );

        // Who allows missing parts gets the ones that have a place by then.
        let (code, out) = stopped("--allow-missing");
        assert_eq!(code, Some(3), "{}", words(&out.stderr));
        let report = json(&out.stdout);
        assert_eq!(report["stopped"], true);
        assert_eq!(report["missing"]["parts"][0]["missing"], 1);
        assert!(dir.join("run/sheet-0.dxf").exists());
        let last = json(words(&out.stderr).lines().last().unwrap().as_bytes());
        let summary = last["summary"].as_str().unwrap();
        assert!(summary.starts_with("Stopped after "), "{summary}");
        assert!(summary.contains(" of 300 s. 4 of 5 parts "), "{summary}");
        assert!(summary.contains("1 × bar-1 is missing."), "{summary}");
        let why = " The search was stopped before every part had a place.";
        assert!(summary.contains(why), "{summary}");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_second_press_quits_at_once_and_leaves_nothing() {
        // The first press can end a search before the second one comes, so there is
        // more than one try.
        for _ in 0..10 {
            let dir = folder();
            let mut nest = started(&dir, "--sheet 600x400 --quantity 200 --out-dir run");
            let mut said = BufReader::new(nest.stderr.take().unwrap()).lines();
            said.next().unwrap().unwrap();
            signal(&nest, "-INT");
            while !said.next().unwrap().unwrap().contains("stopping") {}
            signal(&nest, "-INT");
            let code = end(&mut nest);
            let left = names(&dir);
            assert!(left.iter().all(|name| !name.starts_with('.')), "{left:?}");
            match code {
                Some(130) => assert!(!dir.join("run").exists()),
                code => assert_eq!(
                    (code, dir.join("run/report.json").exists()),
                    (Some(4), true)
                ),
            }
            fs::remove_dir_all(dir).unwrap();
            if code == Some(130) {
                return;
            }
        }
        panic!("the second press never came in time");
    }

    #[test]
    fn a_full_disk_leaves_no_folder_that_looks_finished() {
        let dir = folder();
        let program = env!("CARGO_BIN_EXE_nestbolt");
        // The library is larger than a file may be here; the drawing was read before.
        let nest = format!(
            "trap '' XFSZ; ulimit -f 1; exec '{program}' nest parts.svg --sheet 600x400 {SHORT} --out-dir a/run"
        );
        let out = Command::new("sh")
            .args(["-c", &nest])
            .current_dir(&dir)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{}", words(&out.stderr));
        assert_eq!(
            failure(&out),
            ("cannot_write".into(), "a/run/library.json".into())
        );
        assert_eq!(names(&dir), ["broken.svg", "orders", "parts.svg"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_nest_is_written_even_when_nobody_reads_what_it_says() {
        let dir = folder();
        let args = format!("nest parts.svg --sheet 600x400 {SHORT} --out-dir run");
        let mut nest = command(&dir, &args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        drop((nest.stdout.take(), nest.stderr.take()));
        assert_eq!(end(&mut nest), Some(0));
        assert_eq!(nestbolt(&dir, "validate run").status.code(), Some(0));
        fs::remove_dir_all(dir).unwrap();
    }
}
