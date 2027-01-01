//! Every outline drawn is in the cutting files as often as it was asked for, or the last line names it.
use std::{fs, path::PathBuf, process::Command};

use nestbolt_core::project::{Library, Request};
use serde_json::{Value, json};

#[path = "../../core/tests/support/count.rs"]
mod count;

/// Rectangles as `x, y, width, height`, each a closed polyline on its layer, in mm.
fn dxf(outlines: &[(&str, [f64; 4])]) -> String {
    let plates = outlines.iter().map(|&(layer, [x, y, w, h])| {
        (layer, vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]])
    });
    drawing(plates)
}

fn drawing<'a>(outlines: impl Iterator<Item = (&'a str, Vec<[f64; 2]>)>) -> String {
    let mut text =
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n"
            .to_owned();
    for (layer, points) in outlines {
        text += &format!("0\nLWPOLYLINE\n8\n{layer}\n90\n{}\n70\n1\n", points.len());
        for [x, y] in points {
            text += &format!("10\n{x}\n20\n{y}\n");
        }
    }
    text + "0\nENDSEC\n0\nEOF\n"
}

/// A bow tie: its outline crosses itself, so the import skips it. Its lobes cancel out.
fn crossed(x: f64) -> Vec<[f64; 2]> {
    vec![[x, 0.0], [x + 40.0, 30.0], [x + 40.0, 0.0], [x, 30.0]]
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str, drawings: &[(&str, String)]) -> Self {
        let dir =
            std::env::temp_dir().join(format!("nestbolt-count-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for (file, text) in drawings {
            fs::write(dir.join(file), text).unwrap();
        }
        Self(dir)
    }

    /// Nests with these arguments and checks the count of `drawn` outlines. The report and the last line.
    fn nest(&self, drawn: usize, args: &[&str]) -> (Value, String) {
        let run = self.0.join("run");
        let _ = fs::remove_dir_all(&run);
        let out = Command::new(env!("CARGO_BIN_EXE_nestbolt"))
            .arg("nest")
            .args(args)
            .args(["--out-dir", "run", "--seconds", "1", "--repeatable"])
            .args(["--time-limit", "60"])
            .current_dir(&self.0)
            .env("RAYON_NUM_THREADS", "1")
            .output()
            .unwrap();
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(out.status.success(), "{args:?}: {stderr}");
        let last: Value = serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
        let summary = last["summary"].as_str().unwrap().to_owned();
        let read = |name: &str| fs::read_to_string(run.join(name)).unwrap();
        let library: Library = serde_json::from_str(&read("library.json")).unwrap();
        let request: Request = serde_json::from_str(&read("request.json")).unwrap();
        count::expect_counted(&run, &library, &request, drawn, &summary);
        (serde_json::from_str(&read("report.json")).unwrap(), summary)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_part_skipped_at_import_is_named_in_the_last_line_and_the_report() {
    let plate = |x: f64| {
        (
            "CUT",
            vec![[x, 0.0], [x + 80.0, 0.0], [x + 80.0, 60.0], [x, 60.0]],
        )
    };
    let two = [plate(0.0), ("CUT", crossed(100.0)), ("CUT", crossed(200.0))];
    let one = [plate(0.0), plate(100.0), ("CUT", crossed(200.0))];
    let folder = Folder::new(
        "skipped",
        &[
            ("box.dxf", drawing(two.into_iter())),
            ("lid #2.dxf", drawing(one.into_iter())),
            ("tray.dxf", dxf(&[("CUT", [0.0, 0.0, 50.0, 40.0])])),
        ],
    );
    let all = ["box.dxf", "lid #2.dxf", "tray.dxf", "--sheet", "600x400"];
    let (report, summary) = folder.nest(7, &all);
    assert_eq!(
        report["skipped_at_import"],
        json!([{"file": "box.dxf", "parts": 2}, {"file": "lid #2.dxf", "parts": 1}])
    );
    assert!(
        summary.starts_with("All 4 parts are on 1 sheet")
            && summary.contains(
                " NOT IN THIS LAYOUT: 2 parts of box.dxf, 1 part of lid #2.dxf, skipped at import because an \
                 outline crosses or touches itself. Correct the drawing and nest it again."
            ),
        "{summary}"
    );
    // Beside the parts that nobody asked for.
    let (_, summary) = folder.nest(7, &[&all[..], &["--quantity", "box-1=3"]].concat());
    assert!(
        summary.contains("NOT IN THIS LAYOUT: 2 parts of box.dxf")
            && summary.contains(
                "asked for: lid #2-1 (lid #2.dxf), lid #2-2 (lid #2.dxf), tray-1 (tray.dxf)."
            ),
        "{summary}"
    );
    // And with one part filling the sheet.
    folder.nest(3, &["box.dxf", "--sheet", "300x200x1", "--fill"]);
    let (report, summary) = folder.nest(1, &["tray.dxf", "--sheet", "600x400"]);
    assert!(report.get("skipped_at_import").is_none() && !summary.contains("NOT IN"));
}

/// What a missing block held is unknown: the last line and the report name it, each name once.
#[test]
fn a_block_that_a_drawing_lacks_is_named_in_the_last_line_and_the_report() {
    let plate = ("CUT", [0.0, 0.0, 80.0, 60.0]);
    let insert = |name: &str| format!("0\nINSERT\n8\nCUT\n2\n{name}\n10\n100\n20\n0\n");
    let inserts = insert("BRACKET") + &insert("BRACKET") + &insert("Lasche #2");
    let ending = "0\nENDSEC\n0\nEOF";
    let whole = dxf(&[plate]);
    let at = whole.rfind(ending).unwrap();
    let lacking = format!("{}{inserts}{}", &whole[..at], &whole[at..]);
    let symbol = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="200mm" height="100mm" viewBox="0 0 200 100"><rect width="80" height="60"/><use xlink:href="#clip" x="100"/><use/></svg>"##;
    let folder = Folder::new(
        "undefined",
        &[
            ("plate.dxf", lacking),
            ("lid.svg", symbol.to_owned()),
            ("tray.dxf", whole),
        ],
    );
    let all = ["plate.dxf", "lid.svg", "tray.dxf", "--sheet", "600x400"];
    let (report, summary) = folder.nest(3, &all);
    assert_eq!(
        report["undefined_blocks"],
        json!([{"file": "plate.dxf", "names": ["BRACKET", "Lasche #2"]}, {"file": "lid.svg", "names": ["#clip"]}])
    );
    assert!(
        summary.starts_with("All 3 parts are on 1 sheet")
            && summary.contains(
                " CHECK FOR MISSING PARTS: a drawing uses blocks or symbols that it does not define, so nothing \
                 of them is nested: \"BRACKET\", \"Lasche #2\" in plate.dxf; \"#clip\" in lid.svg. If they hold \
                 parts, add them to the drawing and nest it again."
            ),
        "{summary}"
    );
    let (report, summary) = folder.nest(1, &["tray.dxf", "--sheet", "600x400"]);
    assert!(report.get("undefined_blocks").is_none() && !summary.contains("CHECK FOR"));

    // Long names that begin alike are two names: the report has them whole, and the last line shortens them.
    let [left, right] = ["LEFT", "RIGHT"].map(|side| format!("{}{side}", "Ä".repeat(70)));
    let long = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="100mm" viewBox="0 0 200 100"><rect width="80" height="60"/><use href="{left}"/><use href="{right}"/><use href="data:image/svg+xml;base64,{}#a"/></svg>"##,
        "QUJD".repeat(2_000)
    );
    let folder = Folder::new("undefined-long", &[("long.svg", long)]);
    let (report, summary) = folder.nest(1, &["long.svg", "--sheet", "600x400"]);
    assert_eq!(
        report["undefined_blocks"][0]["names"],
        json!([left, right, "data:image/svg+xml;base64"])
    );
    let short = format!("\"{}…\"", "Ä".repeat(60));
    assert!(
        summary.contains(&format!(
            "{short}, {short}, \"data:image/svg+xml;base64\" in long.svg."
        )),
        "{summary}"
    );
}

/// Kept copies count towards the quantity: fewer than are kept is refused, and nothing is written.
#[test]
fn fewer_copies_than_are_kept_are_refused_by_name() {
    let plate = dxf(&[("CUT", [0.0, 0.0, 80.0, 60.0])]);
    let folder = Folder::new("kept", &[("plate.dxf", plate)]);
    let args = ["plate.dxf", "--sheet", "600x400"];
    folder.nest(1, &[&args[..], &["--quantity", "3"]].concat());
    fs::rename(folder.0.join("run/layout.json"), folder.0.join("kept.json")).unwrap();
    let kept = [&args[..], &["--keep", "kept.json"]].concat();
    folder.nest(1, &[&kept[..], &["--quantity", "4"]].concat());
    let out = Command::new(env!("CARGO_BIN_EXE_nestbolt"))
        .arg("nest")
        .args(&kept)
        .args(["--quantity", "2", "--seconds", "1", "--out-dir", "fewer"])
        .current_dir(&folder.0)
        .output()
        .unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    let refused = "keep has 3 copies of plate-1, but the request asks for 2; quantities include the kept copies";
    assert!(
        !out.status.success() && stderr.contains(refused),
        "{stderr}"
    );
    assert!(!folder.0.join("fewer").exists());
}

#[test]
fn every_sheet_file_holds_the_copies_placed_on_it() {
    let frame = [
        ("CUT", [0.0, 0.0, 80.0, 60.0]),
        ("CUT", [10.0, 10.0, 60.0, 40.0]),
        ("CUT", [100.0, 0.0, 30.0, 20.0]),
        ("CUT", [150.0, 0.0, 70.0, 25.0]),
    ];
    let folder = Folder::new("sheets", &[("frame.dxf", dxf(&frame))]);
    let job = ["frame.dxf", "--sheet", "170x130", "--quantity", "6"];
    let (report, _) = folder.nest(3, &job);
    let sheets = report["validation"]["metrics"]["sheets_used"].as_u64();
    assert!(sheets.unwrap() > 1, "one sheet shows little");
    // Leads are on a layer of their own; the outlines stay whole.
    folder.nest(3, &[&job[..], &["--lead-in", "--kerf", "0.2"]].concat());
}

/// A leftover to use first and what goes on after it hold every copy between them.
#[test]
fn copies_on_a_sheet_that_is_used_first_and_on_the_next_add_up() {
    let plate = dxf(&[("CUT", [0.0, 0.0, 60.0, 40.0])]);
    let folder = Folder::new("first", &[("plate.dxf", plate)]);
    let request = json!({"parts": [{"id": "plate-1", "quantity": 5}], "spacing_mm": 1, "sheets": [
        {"id": "stock", "width_mm": 300, "height_mm": 200, "count": 1},
        {"id": "leftover", "width_mm": 130, "height_mm": 45, "count": 1, "use_first": true}]});
    fs::write(folder.0.join("request.json"), request.to_string()).unwrap();
    folder.nest(1, &["plate.dxf", "--request", "request.json"]);
    let layout = fs::read_to_string(folder.0.join("run/layout.json")).unwrap();
    let layout: Value = serde_json::from_str(&layout).unwrap();
    let on = |stock: &str| {
        let sheets = layout["sheets"].as_array().unwrap().iter();
        let ids: Vec<_> = (sheets.filter(|s| s["stock_id"] == stock))
            .map(|s| &s["id"])
            .collect();
        let copies = layout["placements"].as_array().unwrap().iter();
        copies.filter(|p| ids.contains(&&p["sheet_id"])).count()
    };
    assert_eq!((on("leftover"), on("stock")), (2, 3));
}

/// Both files would give a part "lid-1", and one would go missing: refused with the way out, and nothing is written.
#[test]
fn two_drawings_that_differ_only_in_their_ending_are_refused() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="50mm" height="40mm" viewBox="0 0 50 40"><path d="M0 0H50V40H0Z"/></svg>"#;
    let plate = dxf(&[("CUT", [0.0, 0.0, 80.0, 60.0])]);
    let folder = Folder::new("ending", &[("lid.dxf", plate), ("lid.svg", svg.to_owned())]);
    let out = Command::new(env!("CARGO_BIN_EXE_nestbolt"))
        .args(["nest", "lid.dxf", "lid.svg", "--sheet", "600x400"])
        .args(["--seconds", "1", "--out-dir", "run"])
        .current_dir(&folder.0)
        .output()
        .unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        !out.status.success() && stderr.contains("rename a file if two share a name"),
        "{stderr}"
    );
    assert!(!folder.0.join("run").exists());
}

/// Every copy has its engraving in the files, and none of it counts as a part or a hole.
#[test]
fn engraved_outlines_come_with_every_copy_and_are_no_parts() {
    let frame = [
        ("CUT", [0.0, 0.0, 80.0, 60.0]),
        ("MARK", [10.0, 10.0, 60.0, 40.0]),
        ("CUT", [100.0, 0.0, 30.0, 20.0]),
    ];
    let folder = Folder::new("engraved", &[("frame.dxf", dxf(&frame))]);
    let job = ["frame.dxf", "--sheet", "170x130", "--quantity", "3"];
    let (report, _) = folder.nest(2, &[&job[..], &["--engrave-layers", "MARK"]].concat());
    let files = report["files"].as_array().unwrap().iter();
    let marks: usize = (files.map(|f| f.as_str().unwrap()))
        .filter(|f| f.ends_with(".dxf"))
        .map(|f| fs::read_to_string(folder.0.join("run").join(f)).unwrap())
        .map(|text| {
            let lines: Vec<_> = text.lines().map(str::trim).collect();
            let pairs = lines.as_chunks::<2>().0.iter();
            pairs.filter(|pair| **pair == ["8", "MARK"]).count()
        })
        .sum();
    assert_eq!(marks, 3);
}

#[test]
fn a_fill_mode_names_the_design_without_a_copy() {
    // The plank fits, but not beside the plates that cover more.
    let designs = [
        ("CUT", [0.0, 0.0, 95.0, 95.0]),
        ("CUT", [120.0, 0.0, 94.0, 12.0]),
    ];
    let folder = Folder::new("fill", &[("fill.dxf", dxf(&designs))]);
    let request = json!({"parts": [{"id": "fill-1", "quantity": 1}, {"id": "fill-2", "quantity": 4}],
        "sheets": [{"width_mm": 100, "height_mm": 100, "count": 1}], "spacing_mm": 1, "mode": "fill_area"});
    fs::write(folder.0.join("request.json"), request.to_string()).unwrap();
    let (_, summary) = folder.nest(2, &["fill.dxf", "--request", "request.json"]);
    assert!(
        summary.contains(" Without a copy in this layout: fill-2."),
        "{summary}"
    );
}

/// Shared edges are taken out of the outlines, so lengths count here, not outlines.
#[test]
fn shared_edges_and_the_rest_of_the_outlines_add_up() {
    let plates = [
        ("CUT", [0.0, 0.0, 40.0, 30.0]),
        ("CUT", [50.0, 0.0, 20.0, 30.0]),
    ];
    let folder = Folder::new("shared", &[("plates.dxf", dxf(&plates))]);
    let out = Command::new(env!("CARGO_BIN_EXE_nestbolt"))
        .args([
            "nest",
            "plates.dxf",
            "--sheet",
            "62x64",
            "--margin",
            "1",
            "--quantity",
            "3",
        ])
        .args(["--common-line", "--tool-paths", "--out-dir", "run"])
        .args(["--seconds", "1", "--repeatable", "--time-limit", "60"])
        .current_dir(&folder.0)
        .env("RAYON_NUM_THREADS", "1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let shared: f64 = (report["common_line"].as_array().unwrap().iter())
        .map(|sheet| sheet["shared_length_mm"].as_f64().unwrap())
        .sum();
    assert!(shared > 20.0, "nothing is shared: {shared}");
    let files = report["files"].as_array().unwrap().iter();
    let cut: f64 = (files.map(|f| f.as_str().unwrap()))
        .filter(|f| f.ends_with(".dxf"))
        .map(|f| straight_length(&fs::read_to_string(folder.0.join("run").join(f)).unwrap()))
        .sum();
    let drawn = 3.0 * (140.0 + 100.0);
    assert!(
        (cut + shared - drawn).abs() < 0.01,
        "{cut} + {shared} of {drawn}"
    );
}

/// The length of the straight lines and polylines among a DXF file's entities.
fn straight_length(dxf: &str) -> f64 {
    let lines: Vec<_> = dxf.lines().map(str::trim).collect();
    let pairs = lines
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[code, value]| (code, value));
    let entities = pairs.skip_while(|&pair| pair != ("2", "ENTITIES")).skip(1);
    let (mut total, mut points, mut closed) = (0.0, Vec::<[f64; 2]>::new(), false);
    for (code, value) in entities {
        let number = || value.parse::<f64>().unwrap();
        match code {
            "0" => {
                points.extend(closed.then(|| points[0]));
                total += (points.windows(2))
                    .map(|p| (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1]))
                    .sum::<f64>();
                points.clear();
                closed = false;
                if value == "ENDSEC" {
                    break;
                }
                assert!(matches!(value, "LINE" | "LWPOLYLINE"), "{value}");
            }
            "10" | "11" => points.push([number(), 0.0]),
            "20" | "21" => points.last_mut().unwrap()[1] = number(),
            "42" => assert_eq!(number(), 0.0, "an arc"),
            "70" => closed = value.parse::<u32>().unwrap() & 1 == 1,
            _ => {}
        }
    }
    total
}
