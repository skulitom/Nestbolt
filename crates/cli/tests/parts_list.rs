//! Parts lists on the command line: quantities for drawn parts, and rectangles
//! and discs without a drawing, from the files that a spreadsheet saves.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

use serde_json::Value;

/// A new folder with the example drawing and a cut list.
fn folder() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "nestbolt-parts-list-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/parts.svg");
    fs::copy(example, dir.join("parts.svg")).unwrap();
    // As German Excel saves it, in the code page of Western Europe.
    let cabinet = "Teil;Länge;Breite;Anzahl;Material;Stärke;Maserung\r\n\
        Seite;720;560;4;Birke;18;ja\r\nBoden;564,5;560;2;Birke;18;\r\nRückwand;710;590;2;HDF;3;\r\n";
    let bytes: Vec<u8> = cabinet.chars().map(|c| u8::try_from(c).unwrap()).collect();
    fs::write(dir.join("cabinet.csv"), bytes).unwrap();
    dir
}

fn nestbolt(dir: &Path, args: &str) -> Output {
    // A budget of work, not of time: a busy computer only takes longer over the same layout.
    let args = args.replace("--seconds 1", "--repeatable --seconds 1 --time-limit 60");
    Command::new(env!("CARGO_BIN_EXE_nestbolt"))
        .args(args.split_whitespace())
        .current_dir(dir)
        .env("RAYON_NUM_THREADS", "1")
        .output()
        .unwrap()
}

fn done(out: &Output) {
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{errors}");
}

fn refused(dir: &Path, args: &str) -> String {
    let out = nestbolt(dir, args);
    assert!(!out.status.success(), "{args}");
    String::from_utf8(out.stderr).unwrap()
}

fn json(path: PathBuf) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// How many copies of each part the run was asked for, and that all are placed.
fn nested(run: &Path) -> Vec<(String, u64)> {
    let request = json(run.join("request.json"));
    let part = |p: &Value| {
        (
            p["id"].as_str().unwrap().into(),
            p["quantity"].as_u64().unwrap(),
        )
    };
    let parts: Vec<_> = request["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(part)
        .collect();
    let metrics = &json(run.join("report.json"))["validation"]["metrics"];
    assert_eq!(
        metrics["placed_parts"],
        parts.iter().map(|p| p.1).sum::<u64>()
    );
    parts
}

fn owned(parts: &[(&str, u64)]) -> Vec<(String, u64)> {
    parts.iter().map(|&(id, n)| (id.to_owned(), n)).collect()
}

#[test]
fn a_cut_list_nests_one_material_without_a_drawing() {
    let dir = folder();
    let both = refused(&dir, "nest cabinet.csv --sheet 1220x2440 --seconds 1");
    assert!(
        both.contains("2 materials") && both.contains("18 mm Birke (6 parts), 3 mm HDF (2 parts)"),
        "{both}"
    );
    assert!(both.contains("chosen with --material"), "{both}");

    let out = nestbolt(
        &dir,
        "nest cabinet.csv --material birke --sets 2 --sheet 1220x2440 --seconds 1 --out-dir run",
    );
    done(&out);
    assert_eq!(
        nested(&dir.join("run")),
        owned(&[("Seite", 8), ("Boden", 4)])
    );
    let words = String::from_utf8_lossy(&out.stderr);
    assert!(words.contains(r#"cabinet.csv: 12 parts of 2 kinds; name from \"Teil\", size from \"Länge\" × \"Breite\""#), "{words}");
    // The grain runs along the longer side of the sheet, here upright.
    let request = json(dir.join("run/request.json"));
    assert_eq!(
        request["parts"][0]["rotations"]["degrees"],
        serde_json::json!([90.0, 270.0])
    );
    assert_eq!(
        request["parts"][1]["rotations"]["degrees"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    // Cut files have the rectangles at their size: 12 closed outlines.
    let svgs = (0..)
        .map(|n| dir.join(format!("run/sheet-{n}.svg")))
        .take_while(|p| p.exists());
    let cuts: usize = svgs
        .map(|p| fs::read_to_string(p).unwrap().matches("<path id=").count())
        .sum();
    assert_eq!(cuts, 12);
    done(&nestbolt(&dir, "quote run --sheet-cost 40"));
    fs::remove_dir_all(dir).unwrap();
}

/// LibreOffice wrote both files, from one that a program made: the list is on the
/// second sheet, below a merged title, with a formula and a hidden row.
#[test]
fn a_workbook_is_read_as_it_is() {
    let dir = folder();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for name in ["kitchen.xlsx", "kitchen.ods"] {
        fs::copy(fixtures.join(name), dir.join(name)).unwrap();
        let both = refused(&dir, &format!("nest {name} --sheet 1220x2440 --seconds 1"));
        assert!(
            both.contains("Birke 18 (6 parts), HDF 3 (2 parts)"),
            "{both}"
        );
        let out = nestbolt(
            &dir,
            &format!(
                "nest {name} parts.svg --material birke --quantity parts-1=1 --sheet 1220x2440 --seconds 1 --out-dir {name}-run"
            ),
        );
        done(&out);
        assert_eq!(
            nested(&dir.join(format!("{name}-run"))),
            owned(&[("Seite", 4), ("Boden, unten", 2), ("parts-1", 1)])
        );
        let words = String::from_utf8_lossy(&out.stderr);
        for expected in [
            r#"read from the sheet \"Zuschnitt\"; not read: \"Preise\""#,
            "1 hidden row was left out",
            r#"only the parts of \"Birke 18\"; the list also has \"HDF 3\""#,
            r#"not on the list, so not nested: \"parts-1\""#,
        ] {
            assert!(words.contains(expected), "{expected}: {words}");
        }
        let prices = refused(
            &dir,
            &format!("nest {name} --list-sheet preise --sheet 1220x2440 --seconds 1"),
        );
        assert!(
            prices.contains("so their parts would be missing"),
            "{prices}"
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn drawings_beside_a_list_of_sizes_are_cut_too() {
    let dir = folder();
    fs::write(
        dir.join("shelves.csv"),
        "name,length,width,qty\nShelf,60,30,2\n",
    )
    .unwrap();
    let out = nestbolt(
        &dir,
        "nest shelves.csv parts.svg --sheet 600x400 --seconds 1 --out-dir run",
    );
    done(&out);
    assert_eq!(
        nested(&dir.join("run")),
        owned(&[
            ("Shelf", 2),
            ("parts-1", 1),
            ("parts-2", 1),
            ("parts-3", 1),
            ("parts-4", 1)
        ])
    );
    let words = String::from_utf8_lossy(&out.stderr);
    assert!(
        words.contains("shelves.csv: names no drawing, so these are nested too"),
        "{words}"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_list_says_how_many_of_each_drawn_part() {
    let dir = folder();
    fs::write(
        dir.join("order.csv"),
        "file,qty\nFRAME,1\nparts-2,3\nSpacer 30x20,2\ngusset,4\n",
    )
    .unwrap();
    let missing = refused(&dir, "nest parts.svg order.csv --sheet 600x400 --seconds 1");
    assert!(
        missing
            .contains(r#"line 5 (gusset, 4): no part is called "gusset", and the row has no size"#),
        "{missing}"
    );
    assert!(missing.contains("add --skip-rows"), "{missing}");
    assert!(!dir.join("parts-nested").exists());

    fs::write(
        dir.join("order.csv"),
        "part,length,width,qty\nframe,,,1\nparts-2,,,3\nSpacer,30,20,2\ngusset,,,4\n",
    )
    .unwrap();
    let expected = owned(&[("parts-1", 1), ("parts-2", 3), ("Spacer", 2)]);
    let out = nestbolt(
        &dir,
        "nest parts.svg order.csv --skip-rows --sheet 600x400 --seconds 1",
    );
    done(&out);
    assert_eq!(nested(&dir.join("parts-nested")), expected);
    let words = String::from_utf8_lossy(&out.stderr);
    assert!(
        words.contains("LEFT OUT line 5 (gusset, 4)")
            && words.contains("not on the list, so not nested"),
        "{words}"
    );

    // The quantities stay with a library; one can still be changed.
    done(&nestbolt(
        &dir,
        "import order.csv parts.svg --skip-rows --output library.json",
    ));
    done(&nestbolt(
        &dir,
        "nest --library library.json --sheet 600x400 --seconds 1 --out-dir again",
    ));
    assert_eq!(nested(&dir.join("again")), expected);
    done(&nestbolt(
        &dir,
        "nest --library library.json --quantity Spacer=5 --quantity bracket=1 --sheet 600x400 --seconds 1 --out-dir more",
    ));
    assert_eq!(
        nested(&dir.join("more")),
        owned(&[
            ("parts-1", 1),
            ("parts-2", 3),
            ("Spacer", 5),
            ("parts-3", 1)
        ])
    );
    // The first part of the list is not the first part of the library.
    done(&nestbolt(
        &dir,
        "nest --library library.json --fill=tab --sheet 60x40 --seconds 1 --out-dir filled",
    ));
    let filled = json(dir.join("filled/request.json"));
    assert_eq!(filled["parts"][0]["id"], "parts-4");
    let every = refused(
        &dir,
        "nest --library library.json --quantity 5 --sheet 600x400 --seconds 1",
    );
    assert!(
        every.contains(
            "the parts list says how many of each part; to change one, use --quantity ID=5"
        ),
        "{every}"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn quantities_can_come_from_file_names_and_go_to_a_files_parts() {
    let dir = folder();
    let square = |mm: u32| {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{mm}mm" height="{mm}mm" viewBox="0 0 {mm} {mm}"><rect width="{mm}" height="{mm}"/></svg>"#
        )
    };
    fs::write(dir.join("plate_x4.svg"), square(30)).unwrap();
    fs::write(dir.join("lid.svg"), square(20)).unwrap();
    done(&nestbolt(
        &dir,
        "nest plate_x4.svg lid.svg --quantity names --quantity lid-1=2 --sheet 300x200 --seconds 1 --out-dir names",
    ));
    assert_eq!(
        nested(&dir.join("names")),
        owned(&[("plate_x4-1", 4), ("lid-1", 2)])
    );
    done(&nestbolt(
        &dir,
        "nest parts.svg lid.svg --quantity parts=2 --sheet 600x400 --seconds 1 --out-dir kits",
    ));
    assert_eq!(
        nested(&dir.join("kits")),
        owned(&[
            ("parts-1", 2),
            ("parts-2", 2),
            ("parts-3", 2),
            ("parts-4", 2)
        ])
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_list_that_cannot_be_meant_is_refused() {
    let dir = folder();
    fs::write(dir.join("two.csv"), "part,qty\nparts-1,2\n").unwrap();
    fs::write(dir.join("book.xlsx"), b"PK\x03\x04").unwrap();
    fs::write(
        dir.join("request.json"),
        r#"{"parts": [{"id": "parts-1"}], "sheets": [{"width_mm": 600, "height_mm": 400}]}"#,
    )
    .unwrap();
    for (args, message) in [
        (
            "cabinet.csv two.csv --sheet 600x400",
            "give one parts list at a time: cabinet.csv and two.csv are two",
        ),
        (
            "parts.svg book.xlsx --sheet 600x400",
            "this file is damaged: it cannot be unpacked",
        ),
        (
            "parts.svg --sets 2 --sheet 600x400",
            "are for a parts list: add its .csv or .xlsx file",
        ),
        (
            "parts.svg two.csv --request request.json",
            "request.json names its parts, and so does the parts list",
        ),
        // Two orders for one part: the first was left out without a word.
        (
            "parts.svg --quantity parts-1=2 --quantity frame=3 --sheet 600x400",
            "--quantity names parts-1 twice",
        ),
        (
            "parts.svg --quantity 2 --quantity 3 --sheet 600x400",
            "two values for every part: 2 and 3",
        ),
        (
            "parts.svg --quantity lots --sheet 600x400",
            r#"a number, ID=number or names, not "lots""#,
        ),
    ] {
        let text = refused(&dir, &format!("nest {args} --seconds 1"));
        assert!(text.contains(message), "{args}: {text}");
    }
    fs::remove_dir_all(dir).unwrap();
}
