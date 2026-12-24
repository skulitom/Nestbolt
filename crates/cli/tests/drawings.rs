//! Drawings as they come from other people: files of one name, cut short, drawn
//! twice, at the wrong size, or no drawings at all.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

use serde_json::{Value, json};

/// A new folder with these files in it.
fn folder(files: &[(&str, &[u8])]) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "nestbolt-drawings-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    for (name, content) in files {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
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

fn refused(dir: &Path, args: &[&str]) -> String {
    let out = nestbolt(dir, args);
    assert!(!out.status.success(), "{args:?}");
    String::from_utf8(out.stderr).unwrap()
}

/// The same for programs: the code, and the file as it was given.
fn refused_file(dir: &Path, args: &[&str]) -> (String, String) {
    let out = nestbolt(dir, args);
    assert_eq!(out.status.code(), Some(1), "{args:?}");
    let said: Value = serde_json::from_slice(&out.stdout).unwrap();
    let text = |field: &str| said["error"][field].as_str().unwrap_or("").to_owned();
    (text("code"), text("file"))
}

/// Import into a library that is not there yet, and what is said of it.
fn import(dir: &Path, args: &[&str]) -> (Value, Vec<String>) {
    let _ = fs::remove_file(dir.join("library.json"));
    let args = [&["import", "--output", "library.json"], args].concat();
    let out = nestbolt(dir, &args);
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {errors}");
    let said: Value = serde_json::from_slice(&out.stdout).unwrap();
    let said = said["warnings"].as_array().unwrap().iter();
    let said = said.map(|w| w.as_str().unwrap().to_owned()).collect();
    (json_of(&dir.join("library.json")), said)
}

fn json_of(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// Every part of a library by its id, width and holes.
fn parts(library: &Value) -> Vec<(String, f64, usize)> {
    let parts = library["parts"].as_array().unwrap().iter();
    parts
        .map(|p| {
            let side = |i: usize| p["bounds_mm"][i].as_f64().unwrap();
            let width = ((side(2) - side(0)) * 100.0).round() / 100.0;
            let holes = p["holes"].as_array().map_or(0, Vec::len);
            (p["id"].as_str().unwrap().to_owned(), width, holes)
        })
        .collect()
}

fn owned(parts: &[(&str, f64, usize)]) -> Vec<(String, f64, usize)> {
    let parts = parts.iter();
    parts.map(|&(id, w, n)| (id.to_owned(), w, n)).collect()
}

fn svg(shapes: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="300mm" height="200mm" viewBox="0 0 300 200" fill="none" stroke="black">{shapes}</svg>"#
    )
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> String {
    format!(r#"<rect x="{x}" y="{y}" width="{w}" height="{h}"/>"#)
}

/// A DXF that states its unit, with one shape after the other.
fn dxf(unit: u32, entities: &str) -> String {
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n{unit}\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    )
}

fn plate(w: f64, h: f64) -> String {
    format!(
        "0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n{w}\n20\n0\n10\n{w}\n20\n{h}\n10\n0\n20\n{h}\n"
    )
}

fn hole(x: f64, y: f64) -> String {
    format!("0\nCIRCLE\n8\n0\n10\n{x}\n20\n{y}\n30\n0\n40\n3\n")
}

#[test]
fn drawings_of_one_name_are_nested_together_and_told_apart() {
    let small = svg(&rect(0.0, 0.0, 30.0, 20.0));
    let large = svg(&rect(0.0, 0.0, 60.0, 20.0));
    let dir = folder(&[
        ("ada/part.svg", small.as_bytes()),
        ("ben/part.svg", large.as_bytes()),
        ("lid.svg", small.as_bytes()),
        ("lid.dxf", dxf(4, &plate(80.0, 20.0)).as_bytes()),
        ("orders.csv", b"Part,Qty\nada/part,3\nlid.dxf,2\n"),
        ("unclear.csv", b"Part,Qty\npart,3\n"),
    ]);
    const ALL: [&str; 4] = ["ada/part.svg", "ben/part.svg", "lid.svg", "lid.dxf"];
    let (library, said) = import(&dir, &ALL);
    assert_eq!(
        parts(&library),
        owned(&[
            ("ada/part-1", 30.0, 0),
            ("ben/part-1", 60.0, 0),
            ("lid.svg-1", 30.0, 0),
            ("lid.dxf-1", 80.0, 0)
        ])
    );
    assert!(said.is_empty(), "{said:?}");

    fn nest<'a>(more: &[&'a str]) -> Vec<&'a str> {
        let short = ["--sheet", "400x300", "--seconds", "1"];
        [&["nest"][..], &ALL, &short, more].concat()
    }
    // By the folder and name, by the id, and by the whole path.
    let run = nest(&[
        "--quantity",
        "ada/part=2",
        "--quantity",
        "ben/part-1=1",
        "--quantity",
        "lid.dxf=4",
        "--out-dir",
        "run",
    ]);
    let out = nestbolt(&dir, &run);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let wanted = |run: &str| -> Vec<(String, u64)> {
        let request = json_of(&dir.join(run).join("request.json"));
        let parts = request["parts"].as_array().unwrap().iter();
        parts
            .map(|p| {
                (
                    p["id"].as_str().unwrap().into(),
                    p["quantity"].as_u64().unwrap(),
                )
            })
            .collect()
    };
    let found = |parts: &[(&str, u64)]| -> Vec<(String, u64)> {
        parts.iter().map(|&(id, n)| (id.into(), n)).collect()
    };
    assert_eq!(
        wanted("run"),
        found(&[("ada/part-1", 2), ("ben/part-1", 1), ("lid.dxf-1", 4)])
    );
    // The run folder is as good as any other.
    let out = nestbolt(&dir, &["export", "run", "--out-dir", "again"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let error = refused(&dir, &nest(&["--quantity", "part=2", "--out-dir", "none"]));
    assert!(
        error.contains(
            r#"2 drawings are called "part"; write which one: "ada/part.svg", "ben/part.svg""#
        ),
        "{error}"
    );
    // A parts list says which one too.
    let out = nestbolt(&dir, &nest(&["orders.csv", "--out-dir", "listed"]));
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let listed = wanted("listed");
    assert_eq!(listed, found(&[("ada/part-1", 3), ("lid.dxf-1", 2)]));
    let error = refused(&dir, &nest(&["unclear.csv", "--out-dir", "none"]));
    assert!(
        error.contains("line 2 (part, 3)") && error.contains(r#"2 drawings are called "part""#),
        "{error}"
    );
    assert!(!dir.join("none").exists());

    let error = refused(
        &dir,
        &["import", "lid.svg", "./lid.svg", "--output", "twice.json"],
    );
    assert!(
        error.contains("./lid.svg is given twice, also as lid.svg") && error.contains("--quantity"),
        "{error}"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_drawing_that_was_cut_short_is_refused_or_says_so_first() {
    let whole = dxf(
        4,
        &[
            plate(100.0, 60.0),
            hole(20.0, 20.0),
            hole(60.0, 20.0),
            hole(80.0, 40.0),
        ]
        .concat(),
    );
    let last = whole.find("0\nCIRCLE\n8\n0\n10\n80").unwrap();
    let whole_svg = svg(&(rect(0.0, 0.0, 60.0, 40.0) + &rect(10.0, 10.0, 9.0, 9.0)));
    let dir = folder(&[
        ("whole.dxf", whole.as_bytes()),
        ("inside.dxf", &whole.as_bytes()[..last + 24]),
        ("between.dxf", &whole.as_bytes()[..last]),
        (
            "no end.dxf",
            whole.strip_suffix("0\nEOF\n").unwrap().as_bytes(),
        ),
        ("half.svg", &whole_svg.as_bytes()[..whole_svg.len() - 30]),
    ]);
    let (library, said) = import(&dir, &["whole.dxf"]);
    assert_eq!(parts(&library), owned(&[("whole-1", 100.0, 3)]));
    assert!(said.is_empty(), "{said:?}");

    let error = refused(&dir, &["import", "inside.dxf", "--output", "none.json"]);
    assert!(
        error.contains("inside.dxf: the file is cut short: it stops in the middle of a shape, after 3 whole ones"),
        "{error}"
    );
    let among = [
        "import",
        "whole.dxf",
        "./inside.dxf",
        "--output",
        "none.json",
    ];
    assert_eq!(
        refused_file(&dir, &among),
        ("file_refused".into(), "./inside.dxf".into())
    );
    // Two shapes are whole, and nothing in the file tells how many there were.
    let (library, said) = import(&dir, &["between.dxf"]);
    assert_eq!(parts(&library), owned(&[("between-1", 100.0, 2)]));
    assert!(
        said[0].contains("stops before its proper end, after 3 shapes")
            && said[0].contains("Check that every part and hole is there"),
        "{said:?}"
    );
    let (library, said) = import(&dir, &["no end.dxf"]);
    assert_eq!(parts(&library), owned(&[("no end-1", 100.0, 3)]));
    assert!(said[0].contains("none of its shapes"), "{said:?}");

    let error = refused(&dir, &["import", "half.svg", "--output", "none.json"]);
    assert!(
        error.contains("the file is cut short, it stops before its closing </svg>"),
        "{error}"
    );
    assert!(!dir.join("none.json").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn layers_chosen_by_name_lose_no_outline_and_the_message_says_how_to_choose() {
    let plate = format!(
        r#"<g id="Cutouts">{}</g><g id="Body">{}</g>"#,
        rect(10.0, 10.0, 14.0, 14.0) + &rect(40.0, 10.0, 14.0, 14.0),
        rect(0.0, 0.0, 70.0, 40.0)
    );
    let dir = folder(&[("plate.svg", svg(&plate).as_bytes())]);
    let (library, said) = import(&dir, &["plate.svg"]);
    assert_eq!(parts(&library), owned(&[("plate-1", 70.0, 2)]));
    assert!(
        said[0].contains(r#"1 closed outline on "Body""#)
            && said[0].contains("choose the layers to cut with --layers"),
        "{said:?}"
    );
    let (library, said) = import(&dir, &["plate.svg", "--layers", "Cutouts"]);
    assert_eq!(parts(&library).len(), 2);
    assert!(
        said.iter().all(|w| !w.contains("choose the layers")),
        "{said:?}"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cut_layers_are_chosen_for_one_drawing_or_for_all() {
    let on =
        |layer: &str, x: f64, w: f64| format!(r#"<g id="{layer}">{}</g>"#, rect(x, 0.0, w, 9.0));
    let door = svg(&(on("PROFILE_THRU", 0.0, 80.0) + &on("t=3", 100.0, 20.0)));
    let dir = folder(&[
        ("ada/door.svg", door.as_bytes()),
        ("lid.svg", svg(&on("0", 0.0, 50.0)).as_bytes()),
    ]);
    let widths = |layers: &[&str]| -> Vec<f64> {
        let flags = layers.iter().flat_map(|l| ["--layers", l]);
        let args = ["ada/door.svg", "lid.svg"].into_iter().chain(flags);
        let (library, _) = import(&dir, &args.collect::<Vec<_>>());
        parts(&library).iter().map(|p| p.1).collect()
    };
    // The lid has no such layer, and keeps its own.
    assert_eq!(widths(&["door.svg=PROFILE_THRU"]), [80.0, 50.0]);
    assert_eq!(widths(&["ada/door.svg=t=3", "0"]), [20.0, 50.0]);
    assert_eq!(widths(&["door.svg=PROFILE_THRU,t=3"]), [80.0, 20.0, 50.0]);
    let (library, _) = import(&dir, &["ada/door.svg", "--layers", "t=3"]);
    assert_eq!(parts(&library), owned(&[("door-1", 20.0, 0)]));

    for (layers, problem) in [
        (
            "PROFILE_THRU",
            "cannot import lid.svg: unknown layer \"PROFILE_THRU\"; choose from: 0\nFor layers of one drawing, name it: --layers FILE=A,B",
        ),
        (
            "dor.svg=PROFILE_THRU",
            "--layers names \"dor.svg\", which is none of the drawings: door.svg, lid.svg",
        ),
    ] {
        let args = ["import", "ada/door.svg", "lid.svg", "--layers", layers];
        let error = refused(&dir, &[&args[..], &["--output", "none.json"]].concat());
        assert!(error.contains(problem), "{layers}: {error}");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_ring_is_said_to_be_one_and_solid_makes_it_whole() {
    let twice = svg(&(rect(10.0, 10.0, 100.0, 60.0) + &rect(10.3, 10.3, 99.4, 59.4)));
    let wallet = svg(&format!(
        r#"{}<g stroke="red" stroke-dasharray="3 2">{}</g>{}"#,
        rect(10.0, 10.0, 200.0, 90.0),
        rect(14.0, 14.0, 192.0, 82.0),
        rect(30.0, 30.0, 5.0, 5.0)
    ));
    let dir = folder(&[
        ("door.svg", twice.as_bytes()),
        ("wallet.svg", wallet.as_bytes()),
    ]);
    let (library, said) = import(&dir, &["door.svg", "wallet.svg"]);
    assert_eq!(
        parts(&library),
        owned(&[
            ("door-1", 100.0, 1),
            ("wallet-1", 200.0, 1),
            ("wallet-2", 5.0, 0)
        ])
    );
    assert!(
        said[0].contains(r#""door-1" is a ring only 0.3 mm wide"#)
            && said[0].contains("make it solid with --solid"),
        "{said:?}"
    );
    assert!(
        said[1].contains(r#""wallet-1" is a ring 4.0 mm wide"#)
            && said[1].contains("make the part solid with --solid"),
        "{said:?}"
    );
    let (library, said) = import(
        &dir,
        &["door.svg", "wallet.svg", "--solid", "door-1,wallet-1"],
    );
    assert_eq!(
        parts(&library),
        owned(&[("door-1", 100.0, 0), ("wallet-1", 200.0, 1)])
    );
    assert!(
        said[0].contains("1 line drawn twice is left out"),
        "{said:?}"
    );
    assert!(
        said[1].contains("1 inner line is engraved, not cut"),
        "{said:?}"
    );

    let args = [
        "nest",
        "wallet.svg",
        "--solid",
        "wallet-1",
        "--sheet",
        "300x200",
        "--seconds",
        "1",
        "--out-dir",
        "run",
    ];
    let out = nestbolt(&dir, &args);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // The outline and the rivet hole are cut, the stitching is on a layer of its own.
    let dxf = fs::read_to_string(dir.join("run/sheet-0.dxf")).unwrap();
    let on = |layer: &str| {
        dxf.replace("\r\n", "\n")
            .matches(&format!("\n8\n{layer}\n"))
            .count()
    };
    assert_eq!((on("CUT"), on("ENGRAVE-INNER")), (2, 1), "{dxf}");

    let error = refused(
        &dir,
        &[
            "import",
            "door.svg",
            "--solid",
            "lid-1",
            "--output",
            "none.json",
        ],
    );
    assert!(
        error.contains(r#"unknown part id "lid-1"; these files have: door-1"#),
        "{error}"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_wrong_size_is_corrected_for_one_drawing_or_for_all() {
    let bare = |w: u32| {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} 60" fill="none" stroke="black"><rect width="{w}" height="60"/></svg>"#
        )
    };
    let dir = folder(&[
        // Millimetres, saved as inches.
        ("order/plate.dxf", dxf(1, &plate(140.0, 90.0)).as_bytes()),
        ("panel.dxf", dxf(4, &plate(140.0, 90.0)).as_bytes()),
        ("by hand.svg", bare(90).as_bytes()),
    ]);
    let sizes = |args: &[&str]| -> Vec<f64> {
        let (library, _) = import(&dir, args);
        parts(&library).iter().map(|p| p.1).collect()
    };
    let both = ["order/plate.dxf", "panel.dxf"];
    let with = |scales: &[&str]| -> Vec<f64> {
        let flags = scales.iter().flat_map(|s| ["--scale", s]);
        sizes(&both.into_iter().chain(flags).collect::<Vec<_>>())
    };
    assert_eq!(with(&[]), [3556.0, 140.0]);
    assert_eq!(with(&["plate.dxf=1/25.4"]), [140.0, 140.0]);
    assert_eq!(with(&["order/plate.dxf=1/25.4", "2"]), [140.0, 280.0]);
    assert_eq!(with(&["0.5"]), [1778.0, 70.0]);

    let (library, said) = import(&dir, &["order/plate.dxf", "--scale", "1/25.4"]);
    assert_eq!(
        said,
        [
            "plate.dxf: every size is multiplied by 0.03937, as asked: the largest part is now 140.0 mm"
        ]
    );
    assert_eq!(library["imports"][0]["report"]["scale"], json!(1.0 / 25.4));

    // A size that is a guess is offered in millimetres too.
    let (_, said) = import(&dir, &["by hand.svg"]);
    assert!(
        said[0].contains("often in mm: then it is 90.0 mm")
            && said[0].contains("--svg-user-unit-mm 1"),
        "{said:?}"
    );
    assert_eq!(sizes(&["by hand.svg", "--svg-user-unit-mm", "1"]), [90.0]);

    for (scale, problem) in [
        (
            "lid.dxf=2",
            "which is none of the drawings: plate.dxf, panel.dxf",
        ),
        (
            "plate.dxf=big",
            "--scale takes a number such as 25.4 or 1/25.4",
        ),
        ("0", "--scale takes a number such as 25.4 or 1/25.4"),
    ] {
        let args = [
            &["import"][..],
            &both,
            &["--scale", scale, "--output", "none.json"],
        ]
        .concat();
        let error = refused(&dir, &args);
        assert!(error.contains(problem), "{scale}: {error}");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_file_that_is_no_drawing_is_called_what_it_is() {
    let zip = |entry: &str| {
        // A local header and nothing more: its name tells enough.
        let mut bytes = b"PK\x03\x04\x14\0\0\0\0\0".to_vec();
        bytes.extend([0; 16]);
        bytes.extend((entry.len() as u16).to_le_bytes());
        bytes.extend([0, 0]);
        bytes.extend(entry.as_bytes());
        bytes
    };
    let dir = folder(&[
        ("logo.svg", b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01"),
        ("keyring.docx", &zip("word/document.xml")),
        ("class.svg", &zip("a.svg")),
        ("bracket.dxf", b"AC1027\0\0\0\0\0"),
        ("lid.dxf", b"%PDF-1.7\n"),
    ]);
    for (file, said) in [
        ("logo.svg", "this is a photo, not a drawing"),
        ("keyring.docx", "Word"),
        ("class.svg", "Unpack it"),
        ("bracket.dxf", "DWG"),
        ("lid.dxf", "PDF"),
    ] {
        let error = refused(&dir, &["import", file, "--output", "none.json"]);
        assert!(
            error.contains(said) && error.contains(file),
            "{file}: {error}"
        );
        assert!(
            !error.contains("UTF-8") && error.trim().lines().count() == 1,
            "{file}: {error}"
        );
        let failure = refused_file(&dir, &["import", file, "--output", "none.json"]);
        assert_eq!(failure, ("file_refused".into(), file.into()));
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_gap_that_can_be_closed_is_not_called_too_large() {
    // Two halves of an outline, this far apart at both ends.
    let halves = |gap: f64| {
        svg(&format!(
            r#"<path d="M0 0H60V20"/><path d="M60 {}V40H0V{gap}"/>"#,
            20.0 + gap
        ))
    };
    let dir = folder(&[
        ("house.svg", halves(0.4).as_bytes()),
        ("wide.svg", halves(1.6).as_bytes()),
    ]);
    let error = refused(&dir, &["import", "house.svg", "--output", "none.json"]);
    assert!(
        error.contains("the next lines begin up to 0.400000 mm away")
            && error.contains("add --close-gaps 0.4"),
        "{error}"
    );
    let (library, _) = import(&dir, &["house.svg", "--close-gaps", "0.4"]);
    assert_eq!(parts(&library), owned(&[("house-1", 60.0, 0)]));
    let error = refused(&dir, &["import", "wide.svg", "--output", "none.json"]);
    assert!(
        error.contains("limited to 1 mm") && !error.contains("--close-gaps"),
        "{error}"
    );
    fs::remove_dir_all(dir).unwrap();
}
