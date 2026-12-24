//! What a person has in hand after cutting: a job sheet to print, a table of the
//! parts and labels on the pieces, all with the same numbers and names.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

use serde_json::Value;

fn folder() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "nestbolt-job-sheet-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn nestbolt(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nestbolt"))
        .args(args)
        .current_dir(dir)
        .env("RAYON_NUM_THREADS", "1")
        .output()
        .unwrap()
}

/// What the command told the person, once it has worked.
fn done(out: &Output) -> String {
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{said}");
    said
}

fn json(path: PathBuf) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// Two drawings: a bracket alone in its file, and a box with a front and a lid.
fn shop(dir: &Path) {
    let svg = |shapes: &str| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="100mm" viewBox="0 0 200 100"><g fill="none" stroke="#000000">{shapes}</g></svg>"##
        )
    };
    let bracket = r#"<path d="M 0 0 H 60 V 20 H 20 V 60 H 0 Z"/><circle cx="10" cy="10" r="3"/>"#;
    let box_ = r#"<rect id="front" x="0" y="0" width="80" height="50"/><rect id="path7" x="100" y="0" width="80" height="60"/>"#;
    fs::write(dir.join("BR-101_rev2.svg"), svg(bracket)).unwrap();
    fs::write(dir.join("box.svg"), svg(box_)).unwrap();
}

#[test]
fn after_cutting_a_person_can_tell_which_piece_is_which() {
    let dir = folder();
    shop(&dir);
    let out = nestbolt(
        &dir,
        &[
            "nest",
            "BR-101_rev2.svg",
            "box.svg",
            "--sheet",
            "300x200",
            "--quantity",
            "2",
            "--labels",
            "number",
            "--seconds",
            "1",
            "--repeatable",
            "--out-dir",
            "run",
        ],
    );
    let said = done(&out);
    let run = dir.join("run");
    // The person is told, and so is a program.
    assert!(said.contains("job-sheet.html"), "{said}");
    let report = json(run.join("report.json"));
    assert_eq!(report["job_sheet"], "job-sheet.html");
    assert_eq!(report["parts_table"], "parts.csv");
    // On paper: number and name of every part.
    let sheet = fs::read_to_string(run.join("job-sheet.html")).unwrap();
    for name in ["BR-101_rev2", "front", "box-2"] {
        assert!(sheet.contains(name), "{name} is not on the job sheet");
    }
    assert!(sheet.contains("Sheet 1 <small>of 1</small>"));
    // On the pieces.
    let svg = fs::read_to_string(run.join("sheet-0.svg")).unwrap();
    assert!(svg.contains(r#"<g id="LABEL""#));
    let dxf = fs::read_to_string(run.join("sheet-0.dxf")).unwrap();
    assert!(dxf.contains("\r\nLABEL\r\n") || dxf.contains("\nLABEL\n"));
}

/// An SVG file without its labels.
fn unlabelled(svg: &str) -> String {
    let from = svg.find("<g id=\"LABEL\"").expect("labels");
    let to = from + svg[from..].find("</g>\n").unwrap() + 5;
    svg[..from].to_owned() + &svg[to..]
}

#[test]
fn a_finished_run_gets_labels_and_papers_without_nesting_again() {
    let dir = folder();
    shop(&dir);
    let nest =
        "nest BR-101_rev2.svg box.svg --sheet 24x12in --seconds 1 --repeatable --out-dir run";
    done(&nestbolt(&dir, &nest.split(' ').collect::<Vec<_>>()));
    let read = |file: &str| fs::read_to_string(dir.join(file)).unwrap();
    let layout = read("run/layout.json");
    assert!(!read("run/sheet-0.svg").contains("LABEL"));
    // Sheets in inches have a job sheet in inches, and the table is always in mm.
    assert!(read("run/job-sheet.html").contains("24 × 12 in"));
    assert!(read("run/parts.csv").contains("\r\n1,2,front,box-1,1,80,50\r\n"));

    let export = |args: &str| nestbolt(&dir, &args.split(' ').collect::<Vec<_>>());
    let out = export("export run --labels name --label-height 8 --decimal-comma --out-dir named");
    let said = done(&out);
    assert!(
        said.contains("Print job-sheet.html to see which piece is which."),
        "{said}"
    );
    assert!(
        said.contains("3 pieces have a label on layer LABEL"),
        "{said}"
    );
    let files: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        files["job_sheet"],
        "named/job-sheet.html".replace('/', std::path::MAIN_SEPARATOR_STR)
    );
    assert_eq!(files["labels"]["copies"], 3);
    assert_eq!(
        unlabelled(&read("named/sheet-0.svg")),
        read("run/sheet-0.svg")
    );
    assert!(read("named/parts.csv").contains("\r\n1;2;front;box-1;1;80;50\r\n"));
    assert!(read("named/job-sheet.html").contains("609.6 × 304.8 mm"));
    assert_eq!(read("run/layout.json"), layout);

    // Nothing is written if one of the files is there already.
    fs::create_dir(dir.join("half")).unwrap();
    fs::write(dir.join("half/parts.csv"), "mine").unwrap();
    let refused = export("export run --out-dir half");
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(
        !refused.status.success() && said.contains("parts.csv already exists"),
        "{said}"
    );
    assert_eq!(fs::read_dir(dir.join("half")).unwrap().count(), 1);
}

#[test]
fn labels_of_a_run_can_be_left_out_or_changed_later() {
    let dir = folder();
    shop(&dir);
    let run = |args: &str| nestbolt(&dir, &args.split(' ').collect::<Vec<_>>());
    done(&run(
        "nest box.svg --sheet 300x200 --labels name --label-height 3 --seconds 1 --repeatable --out-dir run",
    ));
    let read = |file: &str| fs::read_to_string(dir.join(file)).unwrap();
    assert_eq!(
        json(dir.join("run/request.json"))["labels"],
        serde_json::json!({"text": "name", "height_mm": 3.0})
    );
    assert_eq!(json(dir.join("run/report.json"))["labels"]["copies"], 2);
    done(&run("export run --labels none --out-dir plain"));
    assert_eq!(
        unlabelled(&read("run/sheet-0.svg")),
        read("plain/sheet-0.svg")
    );
    // The run's own labels stay unless something else is asked for.
    done(&run("export run --out-dir same"));
    assert_eq!(read("same/sheet-0.svg"), read("run/sheet-0.svg"));
    done(&run("export run --label-height 9 --out-dir larger"));
    assert_ne!(read("larger/sheet-0.svg"), read("run/sheet-0.svg"));
    let wrong =
        run("nest box.svg --sheet 300x200 --labels name --label-height 0.2 --out-dir wrong");
    let said = String::from_utf8_lossy(&wrong.stderr);
    assert!(
        said.contains("labels can be 1 to 100 mm high, not 0.2 mm"),
        "{said}"
    );
}
