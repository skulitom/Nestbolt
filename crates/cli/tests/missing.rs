//! What a person gets when not every part has a place: the parts by name, the
//! reason, an exit code of its own, and a layout without them only when asked for.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};

/// A folder with a drawing in it, removed at the end.
struct Shop(PathBuf);

impl Shop {
    fn new(name: &str, shapes: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let id = std::process::id();
        let dir = std::env::temp_dir().join(format!("nestbolt-missing-{name}-{id}-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="900mm" height="400mm" viewBox="0 0 900 400">{shapes}</svg>"#
        );
        fs::write(dir.join("shop.svg"), svg).unwrap();
        Self(dir)
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_nestbolt"))
            .args(args)
            .current_dir(&self.0)
            .env("RAYON_NUM_THREADS", "1")
            .output()
            .unwrap()
    }

    /// Nest the drawing with a budget that does not depend on the computer's speed.
    fn nest(&self, args: &[&str]) -> Output {
        let brief = ["--repeatable", "--seconds", "1", "--time-limit", "120"];
        self.run(&[&["nest", "shop.svg"], args, &brief].concat())
    }

    fn read(&self, path: &str) -> Value {
        serde_json::from_slice(&fs::read(self.0.join(path)).unwrap()).unwrap()
    }

    fn has(&self, path: &str) -> bool {
        self.0.join(path).exists()
    }
}

impl Drop for Shop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn code(out: &Output) -> i32 {
    out.status.code().unwrap()
}

fn errors(out: &Output) -> String {
    String::from_utf8(out.stderr.clone()).unwrap()
}

/// The words of a finished nest: the last line on standard error.
fn summary(out: &Output) -> String {
    let errors = errors(out);
    let last: Value = serde_json::from_str(errors.lines().last().unwrap()).unwrap();
    last["summary"].as_str().unwrap().to_owned()
}

fn cut_files(folder: &Path) -> usize {
    let files = fs::read_dir(folder).unwrap().flatten();
    let names = files.map(|f| f.file_name().into_string().unwrap());
    names.filter(|n| n.starts_with("sheet-")).count()
}

const SQUARE: &str = r#"<rect width="100" height="100"/>"#;

#[test]
fn a_job_that_cannot_fit_is_refused_at_once_with_both_areas() {
    let shop = Shop::new("area", SQUARE);
    let started = Instant::now();
    let nest = ["nest", "shop.svg", "--sheet", "230x230x1", "--quantity"];
    let out = shop.run(&[&nest[..], &["9", "--seconds", "300"]].concat());
    let said = errors(&out);
    assert_eq!(code(&out), 3, "{said}");
    assert!(started.elapsed() < Duration::from_secs(100), "{said}");
    assert!(!said.contains("elapsed_seconds"), "it searched: {said}");
    for part in [
        "they cover 90000 mm² and the 1 sheet given has 48400 mm² inside the margins",
        "more time will not help. At least 2 sheets of the largest size are needed",
        "To place as many parts as fit, add --allow-missing",
    ] {
        assert!(said.contains(part), "{said}");
    }
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(answer["error"]["code"], "parts_missing");
    assert_eq!(answer["error"]["missing"]["area"]["sheets_needed"], 2);
    assert!(!shop.has("shop-nested"));

    // As many as fit, with their files. It is still not what was asked for.
    let out = shop.nest(&["--sheet", "230x230x1", "--quantity", "9", "--allow-missing"]);
    assert_eq!(code(&out), 3, "{}", errors(&out));
    let words = summary(&out);
    assert!(words.starts_with("4 of 9 parts are on 1 sheet"), "{words}");
    assert!(words.contains("5 × shop-1 are missing."), "{words}");
    let report = shop.read("shop-nested/report.json");
    assert_eq!(report["validation"]["valid"], false);
    assert_eq!(report["missing"]["reason"], "too_little_area");
    assert_eq!(report["missing"]["area"]["parts_mm2"], 90000.0);
    assert_eq!(report["missing"]["area"]["sheets_needed"], 2);
    assert_eq!(cut_files(&shop.0.join("shop-nested")), 2);
}

#[test]
fn parts_that_fit_no_sheet_are_all_named_and_the_others_can_be_cut() {
    let shop = Shop::new(
        "large",
        r#"<rect id="tile" width="50" height="50"/><rect id="rail" y="60" width="400" height="20"/><rect id="plate" x="450" width="300" height="250"/>"#,
    );
    let ask = ["--sheet", "230x230", "--quantity", "2"];
    let out = shop.nest(&ask);
    let said = errors(&out);
    assert_eq!(code(&out), 3, "{said}");
    assert!(
        said.contains(
            "2 parts do not fit any sheet at their allowed rotations, and more time will not help: \
             shop-2 (400.0 × 20.0 mm) and shop-3 (300.0 × 250.0 mm); \
             the largest sheet has 220.0 × 220.0 mm inside its margins"
        ),
        "{said}"
    );
    assert!(
        said.contains("To nest the other parts, add --allow-missing"),
        "{said}"
    );
    assert!(!shop.has("shop-nested"));
    // A program reads the same on standard output.
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    let error = &answer["error"];
    assert_eq!(error["code"], "part_too_large");
    assert_eq!(error["part"], "shop-2");
    assert_eq!(error["missing"]["parts"].as_array().unwrap().len(), 2);
    assert_eq!(error["missing"]["parts"][1]["width_mm"], 300.0);
    assert_eq!(error["missing"]["searched"], false);

    let out = shop.nest(&[&ask[..], &["--allow-missing"]].concat());
    assert_eq!(code(&out), 3, "{}", errors(&out));
    let words = summary(&out);
    assert!(words.starts_with("2 of 6 parts are on 1 sheet"), "{words}");
    assert!(
        words.contains("2 × shop-2 and 2 × shop-3 are missing."),
        "{words}"
    );
    let report = shop.read("shop-nested/report.json");
    let missing = &report["missing"];
    assert_eq!(missing["reason"], "too_large");
    let parts: Vec<_> = missing["parts"].as_array().unwrap().iter().collect();
    let told = parts
        .iter()
        .map(|p| (&p["id"], &p["missing"], &p["reason"]));
    let (two, large) = (json!(2), json!("too_large"));
    let ids = [json!("shop-2"), json!("shop-3")];
    assert!(
        told.eq(ids.iter().map(|id| (id, &two, &large))),
        "{missing}"
    );

    // The person said yes, so the folder is good for everything that comes after it.
    for next in [
        &["export", "shop-nested", "--out-dir", "again"][..],
        &["offcut", "shop-nested"],
        &["quote", "shop-nested"],
    ] {
        let out = shop.run(next);
        assert_eq!(code(&out), 0, "{next:?}: {}", errors(&out));
    }
    let same =
        |a: &str, b: &str| fs::read(shop.0.join(a)).unwrap() == fs::read(shop.0.join(b)).unwrap();
    assert!(same("again/sheet-0.svg", "shop-nested/sheet-0.svg"));
    // The final check never calls it complete, and without the yes nothing is cut from it.
    let files = |request: &str| {
        let names = ["library", "request", "layout"];
        let of = |name: &&str| [format!("--{name}"), format!("shop-nested/{name}.json")];
        let mut args: Vec<String> = names.iter().flat_map(of).collect();
        args[3] = request.into();
        args
    };
    let with = |command: &str, request: &str, more: &[&str]| {
        let files = files(request);
        let mut args = vec![command];
        args.extend(files.iter().map(String::as_str));
        args.extend(more);
        shop.run(&args)
    };
    let out = with("validate", "shop-nested/request.json", &[]);
    assert_eq!(code(&out), 1);
    let check: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(check["valid"], false);
    assert_eq!(check["missing"]["parts"], missing["parts"]);
    let mut request = shop.read("shop-nested/request.json");
    assert_eq!(request["allow_missing"], true);
    request.as_object_mut().unwrap().remove("allow_missing");
    fs::write(shop.0.join("strict.json"), request.to_string()).unwrap();
    for (command, more) in [("export", &["--out-dir", "never"][..]), ("quote", &[])] {
        let out = with(command, "strict.json", more);
        let said = errors(&out);
        assert_eq!(code(&out), 1, "{command}: {said}");
        assert!(
            said.contains("shop-2 (400.0 × 20.0 mm)"),
            "{command}: {said}"
        );
        assert!(said.contains("allow_missing"), "{command}: {said}");
    }
    assert!(!shop.has("never"));
}

#[test]
fn a_layout_without_some_parts_is_written_only_when_asked_for() {
    let shop = Shop::new("some", SQUARE);
    // Four squares fit each sheet, and the areas alone allow nine on two.
    let ask = ["--sheet", "230x230x2", "--quantity", "9"];
    let out = shop.nest(&ask);
    let said = errors(&out);
    assert_eq!(code(&out), 3, "{said}");
    for part in [
        "could not place every part in 1 s: allow more time, more sheets or fewer parts",
        "The best layout found holds 8 of 9 parts",
        "Missing: 1 × shop-1. A smaller spacing can help too",
        "To keep the layout that was found, add --allow-missing",
    ] {
        assert!(said.contains(part), "{said}");
    }
    assert!(!shop.has("shop-nested"));

    let out = shop.nest(&[&ask[..], &["--allow-missing"]].concat());
    assert_eq!(code(&out), 3, "{}", errors(&out));
    let words = summary(&out);
    assert!(words.starts_with("8 of 9 parts are on 2 sheets"), "{words}");
    assert!(words.contains("1 × shop-1 is missing."), "{words}");
    let layout = shop.read("shop-nested/layout.json");
    assert_eq!(layout["placements"].as_array().unwrap().len(), 8);
    let report = shop.read("shop-nested/report.json");
    assert_eq!(report["missing"]["reason"], "not_found");
    assert_eq!(report["missing"]["parts"][0]["missing"], 1);
    assert_eq!(report["missing"]["parts"][0]["requested"], 9);
    assert_eq!(report["missing"]["metrics"]["placed_parts"], 8);
    assert_eq!(cut_files(&shop.0.join("shop-nested")), 4);
}

#[test]
fn exit_codes_tell_a_complete_layout_from_a_wrong_command() {
    let shop = Shop::new("codes", SQUARE);
    let out = shop.nest(&["--sheet", "230x230", "--quantity", "5", "--allow-missing"]);
    assert_eq!(code(&out), 0, "{}", errors(&out));
    let words = summary(&out);
    assert!(words.starts_with("All 5 parts are on 2 sheets"), "{words}");
    assert!(!words.contains("missing"), "{words}");
    let report = shop.read("shop-nested/report.json");
    assert_eq!(report["validation"]["valid"], true);
    assert!(report.get("missing").is_none(), "{report}");

    let out = shop.nest(&["--sheet", "230x230", "--quantity", "lid=2"]);
    assert_eq!(code(&out), 1, "{}", errors(&out));
    let out = shop.nest(&["--sheet", "230"]);
    assert_eq!(code(&out), 2, "{}", errors(&out));
    // Not one copy to fill the sheet with: a part without a place too.
    let out = shop.nest(&["--sheet", "90x90", "--fill"]);
    assert_eq!(code(&out), 3, "{}", errors(&out));
}

#[test]
fn a_fill_names_what_it_left_out_and_says_what_its_mode_is_for() {
    let shop = Shop::new(
        "fill",
        r#"<rect id="tile" width="100" height="100"/><rect id="tag" x="150" width="90" height="100"/><rect id="rail" y="150" width="400" height="20"/>"#,
    );
    let library = shop.run(&["import", "shop.svg", "--output", "library.json"]);
    assert_eq!(code(&library), 0, "{}", errors(&library));
    let fill = |mode: &str| {
        let parts = [("shop-1", 4, 1), ("shop-2", 3, 5), ("shop-3", 1, 1)];
        let parts = parts.map(|(id, n, p)| json!({"id": id, "quantity": n, "priority": p}));
        let sheet = json!({"width_mm": 220, "height_mm": 220, "count": 1});
        let request = json!({"parts": parts, "sheets": [sheet], "spacing_mm": 1, "mode": mode});
        fs::write(shop.0.join(format!("{mode}.json")), request.to_string()).unwrap();
        let request = format!("{mode}.json");
        let ask = ["nest", "--library", "library.json", "--request", &request];
        let brief = ["--repeatable", "--seconds", "1", "--time-limit", "120"];
        let out = shop.run(&[&ask[..], &["--out-dir", mode], &brief].concat());
        assert_eq!(code(&out), 0, "{}", errors(&out));
        (summary(&out), shop.read(&format!("{mode}/report.json")))
    };
    let (words, report) = fill("fill_priority");
    // Three tags of priority 5 go first, and one tile finds room beside them.
    assert!(
        words.contains(
            "Left out: 3 × shop-1 and 1 × shop-3. Mode fill_priority places the parts with the highest \
             priority number first and leaves out what does not fit; mode all places every part. \
             Too large for every sheet: shop-3 (400.0 × 20.0 mm)."
        ),
        "{words}"
    );
    assert_eq!(report["validation"]["valid"], true);
    assert_eq!(report["left_out"][0]["missing"], 3);
    assert_eq!(report["left_out"][1]["reason"], "too_large");
    let (words, _) = fill("fill_area");
    assert!(
        words.contains("Mode fill_area covers the most area and leaves out what does not fit"),
        "{words}"
    );
}

#[test]
fn parts_without_a_sheet_after_the_cut_ones_are_named() {
    let shop = Shop::new("cut", SQUARE);
    let out = shop.nest(&["--sheet", "230x230x1", "--quantity", "3"]);
    assert_eq!(code(&out), 0, "{}", errors(&out));
    let again = ["--sheet", "230x230x1", "--quantity", "5", "--keep"];
    let cut = ["shop-nested/layout.json", "--cut-sheets", "sheet-0"];
    let out = shop.nest(&[&again[..], &cut].concat());
    let said = errors(&out);
    assert_eq!(code(&out), 3, "{said}");
    assert!(
        said.contains("every sheet is already cut, and the parts still to place cover 20000 mm²"),
        "{said}"
    );
    assert!(!shop.has("shop-nested-2"));
}
