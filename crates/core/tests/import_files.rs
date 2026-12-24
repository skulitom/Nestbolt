//! Drawings of one name, read together: every part, message and row of a parts
//! list keeps to the file it is from.
use nestbolt_core::{
    import::Options,
    project::{DrawingFile, Library, ListOptions, Request, TakenNames, name_files},
};
use serde_json::{Value, json};

fn plate(w: f64, h: f64) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="300mm" height="200mm" viewBox="0 0 300 200"><rect id="plate" width="{w}" height="{h}"/></svg>"#
    )
}

/// Drawings at these paths, each with one plate as wide as its number.
fn files(paths: &[(&str, f64)]) -> Vec<DrawingFile> {
    let names: Vec<_> = paths.iter().map(|(path, _)| path).collect();
    let called = name_files(&names, &TakenNames::default());
    let files = std::iter::zip(called, paths).map(|(called, (_, width))| DrawingFile {
        text: if called.name.ends_with(".dxf") {
            dxf(*width)
        } else {
            plate(*width, 20.0)
        },
        name: called.name,
        stem: Some(called.stem),
        given_name: called.given_name,
        ..Default::default()
    });
    files.collect()
}

fn dxf(w: f64) -> String {
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n5\n1F\n8\nplate\n90\n4\n70\n1\n10\n0\n20\n0\n10\n{w}\n20\n0\n10\n{w}\n20\n20\n10\n0\n20\n20\n0\nENDSEC\n0\nEOF\n"
    )
}

fn import(paths: &[(&str, f64)]) -> Library {
    Library::import_files(&files(paths), &Options::default()).unwrap()
}

/// Every part with its width and the file it is from.
fn parts(library: &Library) -> Vec<(&str, f64, &str)> {
    let parts = library.parts.iter();
    parts
        .map(|p| {
            (
                p.id.as_str(),
                p.bounds_mm[2] - p.bounds_mm[0],
                library.file_of(p),
            )
        })
        .collect()
}

#[test]
fn drawings_that_share_a_name_are_all_kept() {
    let library = import(&[
        ("x/bracket.svg", 10.0),
        ("x/bracket.dxf", 20.0),
        ("ada/Untitled.svg", 30.0),
        ("ben/Untitled.svg", 40.0),
        ("lid.svg", 50.0),
    ]);
    assert_eq!(
        parts(&library),
        [
            ("bracket.svg-1", 10.0, "bracket.svg"),
            ("bracket.dxf-1", 20.0, "bracket.dxf"),
            ("ada/Untitled-1", 30.0, "ada/Untitled.svg"),
            ("ben/Untitled-1", 40.0, "ben/Untitled.svg"),
            ("lid-1", 50.0, "lid.svg"),
        ]
    );
    // The library says what its ids begin with where the file's name does not.
    let stems: Vec<_> = library.imports.iter().map(|f| f.stem.as_deref()).collect();
    assert_eq!(
        stems,
        [
            Some("bracket.svg"),
            Some("bracket.dxf"),
            Some("ada/Untitled"),
            Some("ben/Untitled"),
            None
        ]
    );
    // One that never had two files of a name is written as it always was.
    let alone = serde_json::to_value(import(&[("lid.svg", 50.0)])).unwrap();
    assert_eq!(alone["imports"][0].as_object().unwrap().len(), 2, "{alone}");
}

#[test]
fn files_given_by_name_alone_are_numbered() {
    // As the browser gives them, and callers that know nothing of `name_files`.
    let files = [
        ("Untitled.svg".to_owned(), plate(30.0, 20.0)),
        ("Untitled.svg".to_owned(), plate(40.0, 20.0)),
        ("Untitled.dxf".to_owned(), dxf(50.0)),
    ];
    let library = Library::import(&files, &Options::default()).unwrap();
    assert_eq!(
        parts(&library),
        [
            ("Untitled.svg-1", 30.0, "Untitled.svg"),
            ("Untitled (2)-1", 40.0, "Untitled (2).svg"),
            ("Untitled.dxf-1", 50.0, "Untitled.dxf"),
        ]
    );
    let given: Vec<_> = library
        .imports
        .iter()
        .map(|f| f.given_name.as_deref())
        .collect();
    assert_eq!(given, [None, Some("Untitled.svg"), None]);
}

#[test]
fn a_file_name_may_have_the_sign_that_ends_it_in_a_source() {
    let library = import(&[("Job #7.svg", 30.0), ("Job.svg", 40.0)]);
    assert_eq!(
        parts(&library),
        [("Job #7-1", 30.0, "Job #7.svg"), ("Job-1", 40.0, "Job.svg")]
    );
    // Its messages and its size question are its own, too.
    assert_eq!(library.named("Job #7").len(), 1);
    assert_eq!(library.named("Job")[0].id, "Job-1");
}

#[test]
fn a_row_that_names_two_files_says_so_instead_of_guessing() {
    let library = import(&[
        ("a/part.svg", 30.0),
        ("b/part.svg", 40.0),
        ("b/lid.svg", 50.0),
        ("lid.dxf", 60.0),
    ]);
    let read = |rows: &str| {
        let mut library = library.clone();
        let list = format!("Part,Qty\n{rows}");
        let report = library
            .add_list("list.csv", &list, &ListOptions::default())
            .unwrap();
        let listed = report
            .parts
            .iter()
            .map(|p| format!("{} ×{}", p.id, p.quantity));
        let reasons = report.problems.iter().map(|p| p.reason.clone());
        (listed.collect::<Vec<_>>(), reasons.collect::<Vec<_>>())
    };
    let (listed, problems) = read("part,2\n");
    assert_eq!(listed, [""; 0]);
    let [problem] = &problems[..] else {
        panic!("{problems:?}");
    };
    assert!(
        problem.contains(
            r#"2 drawings are called "part"; write which one: "a/part.svg", "b/part.svg""#
        ),
        "{problem}"
    );
    // A size beside such a name does not make a part of its own.
    let mut sized = library.clone();
    let report = sized
        .add_list(
            "list.csv",
            "Part,Length,Width,Qty\npart,100,50,2\nshelf,100,50,1\n",
            &ListOptions::default(),
        )
        .unwrap();
    assert_eq!(report.problems.len(), 1, "{:?}", report.problems);
    assert_eq!(report.added, ["shelf"]);

    // Any name that means one file is enough, with or without the ending.
    for (name, id) in [
        ("a/part", "a/part-1"),
        ("b/part.svg", "b/part-1"),
        ("A/Part", "a/part-1"),
        ("a/part-1", "a/part-1"),
        ("lid.dxf", "lid.dxf-1"),
        ("lid.svg", "lid.svg-1"),
    ] {
        let (listed, problems) = read(&format!("{name},3\n"));
        assert_eq!(listed, [format!("{id} ×3")], "{name}: {problems:?}");
    }
    let (_, problems) = read("lid,1\n");
    assert!(
        problems[0].contains(r#""lid.svg", "lid.dxf""#),
        "{problems:?}"
    );
}

#[test]
fn numbered_files_are_told_apart_by_a_list_too() {
    let files = [
        ("part.svg".to_owned(), plate(30.0, 20.0)),
        ("part.svg".to_owned(), plate(40.0, 20.0)),
    ];
    let mut library = Library::import(&files, &Options::default()).unwrap();
    // Exactly "part.svg" is the name of the first, and the name both were given.
    let report = library
        .add_list(
            "list.csv",
            "Part,Qty\npart (2),3\npart,1\n",
            &ListOptions::default(),
        )
        .unwrap();
    assert_eq!(report.parts.len(), 1, "{:?}", report.parts);
    assert_eq!(report.parts[0].id, "part (2)-1");
    assert!(
        report.problems[0].reason.contains("2 drawings are called"),
        "{:?}",
        report.problems
    );
}

#[test]
fn messages_name_the_drawing_they_are_about() {
    let guess = plate(30.0, 20.0).replace(r#" width="300mm" height="200mm""#, "");
    let mut files = files(&[("a/part.svg", 30.0), ("b/part.svg", 40.0)]);
    files[1].text = guess;
    let library = Library::import_files(&files, &Options::default()).unwrap();
    assert_eq!(library.warnings.len(), 1, "{:?}", library.warnings);
    assert!(library.warnings[0].starts_with("b/part.svg: "));
    let request = |id: &str| -> Request {
        let request = json!({
            "sheets": [{"width_mm": 200.0, "height_mm": 200.0}],
            "parts": [{"id": id}],
        });
        serde_json::from_value(request).unwrap()
    };
    assert_eq!(library.guessed_sizes(&request("b/part-1")), ["b/part.svg"]);
    assert_eq!(library.guessed_sizes(&request("a/part-1")), [""; 0]);

    files[1].text = "<svg><rect".into();
    let error = Library::import_files(&files, &Options::default()).unwrap_err();
    assert!(format!("{error:#}").starts_with("cannot import b/part.svg: "));
}

#[test]
fn two_parts_with_one_id_are_named_with_their_files() {
    let library = import(&[("a/part.svg", 30.0), ("b/lid.svg", 40.0)]);
    // As one that was put together from two imports.
    let mut joined: Value = serde_json::to_value(&library).unwrap();
    joined["parts"][1]["id"] = json!("part-1");
    let joined: Library = serde_json::from_value(joined).unwrap();
    let request: Request = serde_json::from_value(json!({
        "sheets": [{"width_mm": 200.0, "height_mm": 200.0}],
        "parts": [{"id": "part-1"}],
    }))
    .unwrap();
    let error = request.job(&joined).unwrap_err().to_string();
    assert!(
        error.contains(
            r#"two parts are called "part-1": "plate" in part.svg and "plate" in lid.svg"#
        ),
        "{error}"
    );
}
