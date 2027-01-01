//! Cuts that break up the scrap between the parts, from the request to the files.
use nestbolt_core::{
    import::Options,
    offcut::{self, OffcutMode},
    offcut_line::Line,
    project::{Library, Request, outcome_as_cut},
    quote::{JobQuote, Pricing},
    skeleton_cuts::{NoCuts, Plan, SheetCuts, note},
};
use nestbolt_validator::{
    Footprint, Polygon, RigidTransform, Units,
    job::{Job, Layout, Placement, Sheet, rectangle},
};
use serde_json::{Value, json};

type Point = [f64; 2];

/// Workshop parts that nobody drew for a customer: a flange, a bracket, a gusset, a frame and a plate.
fn library() -> Library {
    let circle = |cx: f64, cy: f64, r: f64, n: usize| {
        let at = |i: usize| std::f64::consts::TAU * i as f64 / n as f64;
        let corner = |i| format!("{:.3} {:.3}", cx + r * at(i).cos(), cy + r * at(i).sin());
        format!("M{}Z", (0..n).map(corner).collect::<Vec<_>>().join("L"))
    };
    let svg = |name: &str, [w, h]: [u32; 2], d: String| {
        let text = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}mm" height="{h}mm" viewBox="0 0 {w} {h}"><path fill-rule="evenodd" d="{d}"/></svg>"#
        );
        (format!("{name}.svg"), text)
    };
    let files = [
        svg(
            "flange",
            [320, 320],
            circle(160.0, 160.0, 160.0, 96) + &circle(160.0, 160.0, 80.0, 48),
        ),
        svg(
            "bracket",
            [420, 260],
            "M0 0H420V90H110V260H0Z".to_owned() + &circle(55.0, 55.0, 11.0, 24),
        ),
        svg("gusset", [240, 240], "M0 0H240V40L40 240H0Z".into()),
        svg(
            "frame",
            [600, 450],
            "M0 0H600V450H0ZM100 100V350H500V100Z".into(),
        ),
        svg("plate", [300, 200], "M0 0H300V200H0Z".into()),
    ];
    Library::import(&files, &Options::default()).unwrap()
}

fn id<'a>(library: &'a Library, name: &str) -> &'a str {
    let part = library.parts.iter().find(|p| p.id.starts_with(name));
    &part.unwrap().id
}

/// Parts on sheets of one size, placed by hand.
struct Board<'a> {
    library: &'a Library,
    request: Request,
    layout: Layout,
    shapes: Vec<Footprint>,
}

impl<'a> Board<'a> {
    fn new(library: &'a Library, [w, h]: [f64; 2], extra: Value) -> Self {
        let parts: Vec<_> = (library.parts.iter())
            .map(|p| json!({"id": p.id, "quantity": 400, "rotations": {"kind": "free"}}))
            .collect();
        let mut whole = json!({"parts": parts, "mode": "fill_area", "sheets": [{"width_mm": w, "height_mm": h, "count": 9}]});
        (whole.as_object_mut().unwrap()).extend(extra.as_object().unwrap().clone());
        Self {
            library,
            request: serde_json::from_value(whole).unwrap(),
            layout: Layout {
                version: 1,
                units: Units::Mm,
                sheets: vec![],
                placements: vec![],
            },
            shapes: vec![],
        }
        .sheet()
    }

    fn sheet(mut self) -> Self {
        self.layout.sheets.push(Sheet {
            id: format!("sheet-{}", self.layout.sheets.len()),
            stock_id: "sheet-type-1".into(),
        });
        self.shapes.clear();
        self
    }

    /// With the lower left corner of its box at a point; not when it would come nearer than
    /// `gap` to another part.
    fn put(&mut self, name: &str, [x, y]: Point, degrees: f64, gap: f64) -> bool {
        let part = id(self.library, name);
        let drawn = self.library.parts.iter().find(|p| p.id == part).unwrap();
        let mut transform = RigidTransform {
            rotation_radians: degrees.to_radians(),
            ..Default::default()
        };
        let polygon = drawn.polygon.clone();
        let [x0, y0, ..] = Footprint::new(&polygon, Units::Mm, transform)
            .unwrap()
            .bounds();
        transform.translation = [x - x0, y - y0];
        let shape = Footprint::new(&polygon, Units::Mm, transform).unwrap();
        let near = |other: &Footprint| {
            let pair = shape.compare(other, gap).unwrap();
            pair.overlap_area > 0.0 || pair.clearance_violation
        };
        if self.shapes.iter().any(near) {
            return false;
        }
        let same = self.layout.placements.iter().filter(|p| p.part_id == part);
        self.layout.placements.push(Placement {
            part_id: part.to_owned(),
            copy_index: same.count() as u32,
            sheet_id: self.layout.sheets.last().unwrap().id.clone(),
            transform,
        });
        self.shapes.push(shape);
        true
    }

    fn with(&self, extra: Value) -> Request {
        let mut whole = serde_json::to_value(&self.request).unwrap();
        (whole.as_object_mut().unwrap()).extend(extra.as_object().unwrap().clone());
        serde_json::from_value(whole).unwrap()
    }

    fn plan(&self, extra: Value) -> Plan {
        let report = self
            .with(extra)
            .cutting_report(self.library, &self.layout)
            .unwrap();
        let wrong = &report.validation.violations;
        assert!(report.validation.valid, "{wrong:?}");
        report.skeleton_cuts.unwrap()
    }

    fn cuts(&self, extra: Value) -> SheetCuts {
        self.plan(extra).sheets.remove(0)
    }

    fn file(&self, extra: Value, format: &str) -> String {
        let request = self.with(extra);
        self.library
            .export_sheet(&request, &self.layout, "sheet-0", format, None)
            .unwrap()
    }

    fn quote(&self, extra: Value) -> JobQuote {
        let pricing = Pricing {
            sheet_cost: Some(100.0),
            credit_offcut: true,
            ..Pricing::default()
        };
        let request = self.with(extra);
        nestbolt_core::quote::for_request(&request, self.library, &self.layout, &pricing).unwrap()
    }
}

/// The four kinds of sheet that a shop cuts: mixed parts, frames with parts inside, a close
/// grid, and round and slanted parts pushed together.
fn full_sheets(library: &Library) -> Vec<(&'static str, Board<'_>)> {
    let mut random = random(11);
    let mut mixed = Board::new(library, [1500.0, 3000.0], json!({}));
    for round in 0..1500 {
        let (name, w, h) = [
            ("frame", 620.0, 620.0),
            ("bracket", 420.0, 420.0),
            ("flange", 320.0, 320.0),
            ("gusset", 240.0, 240.0),
            ("plate", 300.0, 300.0),
        ][(round / 120).min(4)];
        let at = [
            6.0 + random(1480.0 - w).max(0.0),
            6.0 + random(2980.0 - h).max(0.0),
        ];
        mixed.put(name, at, [0.0, 90.0, 180.0, 270.0][round % 4], 5.0);
    }
    let mut frames = Board::new(library, [1500.0, 3000.0], json!({}));
    for row in 0..6 {
        for column in 0..2 {
            let (x, y) = (
                100.0 + 603.0 * f64::from(column),
                60.0 + 453.0 * f64::from(row),
            );
            assert!(frames.put("frame", [x, y], 0.0, 2.9));
            assert!(frames.put("plate", [x + 110.0, y + 120.0], 0.0, 2.9));
        }
    }
    let mut grid = Board::new(library, [1500.0, 3000.0], json!({}));
    for row in 0..14 {
        for column in 0..4 {
            let at = [
                12.0 + 308.0 * f64::from(column),
                12.0 + 208.0 * f64::from(row),
            ];
            assert!(grid.put("plate", at, 0.0, 7.9));
        }
    }
    let mut tight = Board::new(library, [1500.0, 3000.0], json!({}));
    for row in 0..10 {
        for column in 0..4 {
            let x = 10.0 + 322.0 * f64::from(column) + if row % 2 == 1 { 161.0 } else { 0.0 };
            let at = [x, 10.0 + 279.0 * f64::from(row)];
            assert!(tight.put("flange", at, 0.0, 1.5));
        }
    }
    vec![
        ("mixed", mixed),
        ("frames", frames),
        ("grid", grid),
        ("tight", tight),
    ]
}

/// A number below a limit, the same ones in every run.
fn random(mut seed: u64) -> impl FnMut(f64) -> f64 {
    move |below| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as f64 / (1u64 << 31) as f64 * below
    }
}

fn outer(job: &Job, placement: &Placement) -> Footprint {
    let part = job.parts.iter().find(|p| p.id == placement.part_id);
    let solid = Polygon {
        outer: part.unwrap().geometry[0].outer.clone(),
        holes: vec![],
    };
    Footprint::new(&solid, job.units, placement.transform).unwrap()
}

/// Takes the cuts out of the sheet: those of the parts reach `slot` outside the outlines, the
/// others are as wide as the kerf, with its round end. Counts the pieces of scrap that still
/// lie across a line.
fn still_joined(board: &Board, plan: &Plan, line: Option<&Line>, kerf: f64, slot: f64) -> usize {
    let (job, _) = board.request.job(board.library).unwrap();
    let sheet = &job.stocks[0];
    let cuts = &plan.sheets[0];
    let take = |from: Footprint, what: &Footprint| from.subtract(what).unwrap().unwrap();
    let whole = rectangle(0.0, 0.0, sheet.width, sheet.height);
    let mut left = Footprint::new(&whole, Units::Mm, Default::default()).unwrap();
    for placement in &board.layout.placements {
        left = take(left, &outer(&job, placement).expand(slot).unwrap());
    }
    // What the offcut line cuts off is one piece on purpose.
    for piece in line.iter().flat_map(|l| &l.pieces) {
        let polygon = Polygon {
            outer: piece.outline_mm.clone(),
            holes: vec![],
        };
        left = take(
            left,
            &Footprint::new(&polygon, Units::Mm, Default::default()).unwrap(),
        );
    }
    for [a, b] in &cuts.cuts_mm {
        let low = [0, 1].map(|i| a[i].min(b[i]) - kerf / 2.0);
        let size = [0, 1].map(|i| (a[i] - b[i]).abs() + kerf);
        let band = rectangle(low[0], low[1], size[0], size[1]);
        left = take(
            left,
            &Footprint::new(&band, Units::Mm, Default::default()).unwrap(),
        );
    }
    let across = usize::from(cuts.cuts_mm[0][0][1] == cuts.cuts_mm[0][1][1]);
    let mut at: Vec<f64> = cuts.cuts_mm.iter().map(|cut| cut[0][across]).collect();
    at.dedup();
    let pieces = left.polygons().unwrap();
    let lies_across = |piece: &&Polygon| {
        let reach = |end: fn(f64, f64) -> f64, from: f64| {
            (piece.outer.iter()).map(|p| p[across]).fold(from, end)
        };
        let (low, high) = (reach(f64::min, f64::MAX), reach(f64::max, f64::MIN));
        at.iter().any(|y| low < y - 2.0 && high > y + 2.0)
    };
    pieces.iter().filter(lies_across).count()
}

/// The feature in one test: for the kerf that a person types, the scrap falls apart at every
/// line, on machines that cut beside the outline and on those that cut on it. When the real
/// cut is only 0.3 of that, it stays together, so the test can fail.
#[test]
fn the_scrap_falls_apart_at_every_line() {
    let library = library();
    for (name, board) in full_sheets(&library) {
        for direction in ["horizontal", "vertical"] {
            for kerf in [0.2, 1.5] {
                let case = format!("{name} {direction} {kerf}");
                let cuts = json!({"direction": direction, "pieces": 4, "kerf_mm": kerf});
                let plan = board.plan(json!({"skeleton_cuts": cuts}));
                assert!(plan.sheets[0].count >= 3, "{case}");
                for slot in [kerf, kerf / 2.0] {
                    assert_eq!(still_joined(&board, &plan, None, kerf, slot), 0, "{case}");
                }
                let real = 0.3 * kerf;
                assert!(still_joined(&board, &plan, None, real, real) > 0, "{case}");
            }
        }
    }
}

#[test]
fn lead_ins_do_not_hold_the_scrap_together() {
    let library = library();
    let mut board = Board::new(&library, [1500.0, 1200.0], json!({}));
    for row in 0..3 {
        for column in 0..4 {
            let at = [
                20.0 + 330.0 * f64::from(column),
                20.0 + 345.0 * f64::from(row),
            ];
            assert!(board.put("flange", at, 0.0, 9.0));
        }
    }
    let lead = json!({"kerf_mm": 1.0, "length_mm": 5.0});
    for direction in ["horizontal", "vertical"] {
        for pieces in [2, 3, 5, 9] {
            let cuts = json!({"direction": direction, "pieces": pieces});
            let plan = board.plan(json!({"lead_in": lead, "skeleton_cuts": cuts}));
            assert_eq!(plan.gap_mm, 0.75, "the kerf of the leads sets the distance");
            for slot in [1.0, 0.5] {
                let joined = still_joined(&board, &plan, None, 1.0, slot);
                assert_eq!(joined, 0, "{direction} {pieces} {slot}");
            }
        }
    }
}

/// Distance between two segments, worked out here and not by the engine's geometry kernel.
fn apart([a, b]: [Point; 2], [c, d]: [Point; 2]) -> f64 {
    let sub = |p: Point, q: Point| [p[0] - q[0], p[1] - q[1]];
    let cross = |p: Point, q: Point| p[0] * q[1] - p[1] * q[0];
    let side = |a, b, p| cross(sub(b, a), sub(p, a));
    if side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0 {
        return 0.0;
    }
    let to = |p: Point, [a, b]: [Point; 2]| {
        let (ab, ap) = (sub(b, a), sub(p, a));
        let along = (ab[0] * ap[0] + ab[1] * ap[1]) / (ab[0] * ab[0] + ab[1] * ab[1]);
        let t = along.clamp(0.0, 1.0);
        (ap[0] - t * ab[0]).hypot(ap[1] - t * ab[1])
    };
    (to(a, [c, d]).min(to(b, [c, d])))
        .min(to(c, [a, b]))
        .min(to(d, [a, b]))
}

fn contains(ring: &[Point], [x, y]: Point) -> bool {
    let next = ring.iter().cycle().skip(1);
    let crossed = ring.iter().zip(next).filter(|(a, b)| {
        (a[1] > y) != (b[1] > y) && x < a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1])
    });
    crossed.count() % 2 == 1
}

/// Random sheets with round and slanted parts at any angle, defects, leads and both kinds of
/// offcut line: no cut comes nearer to a part or a defect than the distance, none enters the
/// offcut, and each is as long as it can be.
#[test]
fn no_cut_comes_near_a_part_a_defect_or_the_offcut() {
    let library = library();
    let mut random = random(3);
    let (mut seen, mut stopped) = (0, 0);
    for round in 0..60 {
        let size = [900.0 + random(900.0), 900.0 + random(1600.0)];
        let corner = [random(size[0] - 200.0), random(size[1] - 200.0)];
        let [x, y] = corner;
        let defect = json!([{"outer": [[x, y], [x + 150.0, y + 20.0], [x + 60.0, y + 140.0]]}]);
        let sheet = json!([{"width_mm": size[0], "height_mm": size[1], "defects_mm": if round % 3 == 0 { defect.clone() } else { json!([]) }}]);
        let mut board = Board::new(&library, size, json!({"sheets": sheet}));
        if round % 3 == 0 {
            let hole: Vec<Polygon> = serde_json::from_value(defect).unwrap();
            board
                .shapes
                .push(Footprint::new(&hole[0], Units::Mm, Default::default()).unwrap());
        }
        for _ in 0..60 {
            let name = ["flange", "bracket", "gusset", "plate"][random(4.0) as usize];
            let at = [
                8.0 + random(size[0] - 520.0),
                8.0 + random((size[1] - 520.0) * 0.8),
            ];
            board.put(name, at, random(360.0), 8.0);
        }
        let kerf = [0.07, 0.2, 0.6, 2.5][round % 4];
        let direction = ["horizontal", "vertical"][round / 4 % 2];
        let cuts = json!({"kerf_mm": kerf, "pieces": 2 + round % 9, "direction": direction});
        let mut extra = json!({"skeleton_cuts": cuts});
        let more = extra.as_object_mut().unwrap();
        if round % 5 == 1 {
            more.insert("lead_in".into(), json!({"kerf_mm": kerf, "length_mm": 2.0}));
        }
        if round % 2 == 1 {
            let shape = ["straight", "stepped"][round / 2 % 2];
            more.insert("offcut_line".into(), json!({"shape": shape}));
        }
        let request = board.with(extra);
        let report = request.cutting_report(&library, &board.layout).unwrap();
        assert!(
            report.validation.valid,
            "{:?}",
            report.validation.violations
        );
        let (job, _) = request.job(&library).unwrap();
        let plan = report.skeleton_cuts.unwrap();
        let gap = 0.75 * kerf;
        assert!((plan.gap_mm - gap).abs() < 1e-12);
        let cuts = &plan.sheets[0];
        seen += cuts.count;
        stopped += usize::from(cuts.defect_in_the_way);
        let mut rings: Vec<Vec<Point>> = (board.layout.placements.iter())
            .map(|p| outer(&job, p).polygons().unwrap().remove(0).outer)
            .collect();
        rings.extend(job.stocks[0].defects.iter().map(|d| d.outer.clone()));
        let pieces: Vec<_> = (report.offcut_lines.iter().flatten())
            .flat_map(|l| &l.pieces)
            .map(|p| p.outline_mm.clone())
            .collect();
        for &[a, b] in &cuts.cuts_mm {
            let middle = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let mut nearest = [f64::MAX; 2];
            for ring in &rings {
                assert!(!contains(ring, middle), "round {round}: in a part");
                let next = ring.iter().cycle().skip(1);
                for (&c, &d) in ring.iter().zip(next) {
                    let distance = apart([a, b], [c, d]);
                    assert!(
                        distance > gap - 1e-4,
                        "round {round}: {distance} at {a:?} {b:?}"
                    );
                    for (near, end) in nearest.iter_mut().zip([a, b]) {
                        *near = near.min(apart([end, [end[0], end[1] + 1e-9]], [c, d]));
                    }
                }
            }
            for piece in &pieces {
                assert!(!contains(piece, middle), "round {round}: in the offcut");
            }
            for (near, end) in nearest.into_iter().zip([a, b]) {
                let edge = |i: usize| end[i] == 0.0 || (end[i] - size[i]).abs() < 1e-3;
                let line = |ring: &Vec<Point>| {
                    let next = ring.iter().cycle().skip(1);
                    let to = [end[0], end[1] + 1e-9];
                    (ring.iter().zip(next)).any(|(&c, &d)| apart([end, to], [c, d]) < 2e-3)
                };
                assert!(
                    near < gap + 0.03 || edge(0) || edge(1) || pieces.iter().any(line),
                    "round {round}: the cut ends {near} mm before anything at {end:?}"
                );
            }
        }
        // Nor is one missing: a place on a line that is clear of all that has a cut through it.
        let along = usize::from(cuts.cuts_mm.is_empty() || direction == "vertical");
        let mut lines: Vec<f64> = cuts.cuts_mm.iter().map(|cut| cut[0][1 - along]).collect();
        lines.dedup();
        for at in lines {
            for i in 0..200 {
                let mut place = [at; 2];
                place[along] = size[along] * (f64::from(i) + 0.5) / 200.0;
                let to = [place[0] + 1e-9, place[1]];
                let clear = |ring: &Vec<Point>| {
                    let next = ring.iter().cycle().skip(1);
                    let mut edges = ring.iter().zip(next);
                    !contains(ring, place)
                        && edges.all(|(&c, &d)| apart([place, to], [c, d]) > gap + 0.03)
                };
                let kept = pieces.iter().any(|piece| contains(piece, place));
                if !kept && rings.iter().all(clear) {
                    let mut through = (cuts.cuts_mm.iter()).filter(|cut| cut[0][1 - along] == at);
                    let found =
                        through.any(|[a, b]| a[along] <= place[along] && b[along] >= place[along]);
                    assert!(found, "round {round}: no cut at {place:?}");
                }
            }
        }
    }
    assert!(seen > 500 && stopped > 3, "{seen} cuts, {stopped} defects");
}

/// 1500 x 6000 mm in 4 pieces, across and along.
#[test]
fn the_lines_stand_at_even_distances() {
    let library = library();
    let mut board = Board::new(&library, [1500.0, 6000.0], json!({}));
    assert!(board.put("gusset", [700.0, 1600.0], 0.0, 1.0));
    let plan = board.plan(json!({"skeleton_cuts": {}}));
    let sheet = &plan.sheets[0];
    assert_eq!(
        sheet.cuts_mm,
        [1500.0, 3000.0, 4500.0].map(|y| [[0.0, y], [1500.0, y]])
    );
    assert_eq!(
        (sheet.piece_width_mm, sheet.piece_height_mm),
        (1500.0, 1500.0)
    );
    assert_eq!((sheet.count, sheet.length_mm), (3, 4500.0));
    let along = board.cuts(json!({"skeleton_cuts": {"direction": "vertical"}}));
    let xs: Vec<_> = along.cuts_mm.iter().map(|cut| cut[0][0]).collect();
    // The second line meets the gusset.
    assert_eq!(xs, [375.0, 750.0, 750.0, 1125.0]);
    assert_eq!(
        (along.piece_width_mm, along.piece_height_mm),
        (375.0, 6000.0)
    );
}

#[test]
fn the_files_have_the_cuts_on_their_own_layer_and_nothing_else_changes() {
    let library = library();
    let mut board = Board::new(&library, [1000.0, 900.0], json!({}));
    assert!(board.put("bracket", [20.0, 20.0], 0.0, 1.0));
    assert!(board.put("flange", [500.0, 30.0], 0.0, 1.0));
    let both = json!({"skeleton_cuts": {"pieces": 3}, "offcut_line": {}});
    let line = json!({"offcut_line": {}});
    let (svg, dxf) = (
        board.file(both.clone(), "svg"),
        board.file(both.clone(), "dxf"),
    );
    let count = board.cuts(both).count;
    assert!(svg.contains(r##"<g id="SKELETON" fill="none" stroke="#0000a0" stroke-width="0.1">"##));
    assert_eq!(svg.matches("id=\"SKELETON-").count(), count);
    assert_eq!(dxf.matches("\n8\nSKELETON\n").count(), count);
    // After the parts and before the line that lets the sheet move.
    let place = |text: &str, layer: &str| text.rfind(layer).unwrap();
    for (text, [cut, own, off]) in [
        (&svg, [r#"id="CUT""#, r#"id="SKELETON""#, r#"id="OFFCUT""#]),
        (&dxf, ["\nCUT\n", "\nSKELETON\n", "\nOFFCUT\n"]),
    ] {
        assert!(place(text, cut) < place(text, own) && place(text, own) < place(text, off));
    }
    // The rest of the SVG file is the one without them, to the byte.
    let before = board.file(line.clone(), "svg");
    let (from, to) = (
        svg.find("<g id=\"SKELETON\"").unwrap(),
        svg.find("<g id=\"OFFCUT\"").unwrap(),
    );
    assert_eq!(svg[..from].to_owned() + &svg[to..], before);
    assert!(!board.file(line, "dxf").contains("SKELETON"));
}

/// The importer takes layers by their names and would cut the lines, or ask about them.
#[test]
fn a_file_with_the_cuts_reads_back_as_the_same_parts() {
    let library = library();
    let mut board = Board::new(&library, [1000.0, 900.0], json!({}));
    for (name, at) in [
        ("bracket", [20.0, 20.0]),
        ("flange", [500.0, 30.0]),
        ("frame", [20.0, 400.0]),
    ] {
        assert!(board.put(name, at, 0.0, 1.0));
    }
    let areas = |library: &Library| {
        let mut areas: Vec<_> = library.parts.iter().map(|p| p.area_mm2.round()).collect();
        areas.sort_by(f64::total_cmp);
        areas
    };
    let read = |text: String, format: &str| {
        let name = format!("sheet-0.{format}");
        Library::import(&[(name, text)], &Options::default()).unwrap()
    };
    for format in ["svg", "dxf"] {
        for direction in ["horizontal", "vertical"] {
            let cuts = json!({"skeleton_cuts": {"direction": direction, "pieces": 7}});
            let back = read(board.file(cuts, format), format);
            let plain = read(board.file(json!({}), format), format);
            assert_eq!(back.parts.len(), 3);
            assert_eq!(areas(&back), areas(&plain), "{format} {direction}");
        }
    }
}

#[test]
fn nothing_promises_a_piece_that_is_cut_up() {
    let library = library();
    // Parts along the left side: the largest leftover stands beside them, not above.
    let mut board = Board::new(&library, [1500.0, 1000.0], json!({}));
    for row in 0..4 {
        assert!(board.put("plate", [10.0, 10.0 + 210.0 * f64::from(row)], 0.0, 5.0));
    }
    let leftover = |extra: &Value, mode: OffcutMode| {
        let options = offcut::Options {
            mode,
            ..offcut::Options::default()
        };
        let request = board.with(extra.clone());
        offcut::for_request(&request, &library, &board.layout, None, options).unwrap()
    };
    let plain = json!({});
    let cuts = json!({"skeleton_cuts": {"pieces": 3}});
    let line = json!({"offcut_line": {}});
    let both = json!({"skeleton_cuts": {"pieces": 3}, "offcut_line": {}});
    let whole = 1500.0 * 1000.0;
    for mode in [OffcutMode::Rectangular, OffcutMode::Exact] {
        assert_eq!(leftover(&plain, mode).remnants.len(), 1);
        let none = leftover(&cuts, mode);
        assert!(none.remnants.is_empty() && none.total_area_mm2 == 0.0);
        assert_eq!(none.cut_up, ["sheet-0"]);
        // What the line cuts off, right of the parts, and nothing of the rest.
        for extra in [&line, &both] {
            let kept = leftover(extra, mode);
            assert_eq!((kept.remnants.len(), kept.cut_up.len()), (1, 0));
            assert!((kept.total_area_mm2 - 1185.0 * 1000.0).abs() < 1.0);
            assert_eq!(kept.remnants[0].origin_mm, [315.0, 0.0]);
        }
    }

    let quote = board.quote(cuts.clone());
    assert!(board.quote(plain.clone()).trailing_offcut_area_mm2 > 0.0);
    assert_eq!(quote.trailing_offcut_area_mm2, 0.0);
    assert_eq!(quote.sheets[0].trailing_offcut_height_mm, 0.0);
    assert_eq!(quote.costs.as_ref().unwrap().offcut_credit, 0.0);
    assert!((quote.utilization - quote.placed_area_mm2 / whole).abs() < 1e-12);
    assert_eq!(quote.material_area_mm2, whole);
    let text = quote.to_markdown();
    assert!(
        !text.contains("without the offcut") && !text.contains("offcut:**"),
        "{text}"
    );
    for extra in [&line, &both] {
        let kept = board.quote(extra.clone());
        assert!((kept.costs.as_ref().unwrap().offcut_credit - 79.0).abs() < 1e-3);
        assert!((kept.material_area_mm2 - 315.0 * 1000.0).abs() < 1.0);
        assert_eq!(kept.sheets[0].trailing_offcut_height_mm, 1000.0);
        let text = kept.to_markdown();
        assert!(
            text.contains("without the offcut behind the offcut line"),
            "{text}"
        );
        assert!(
            text.contains("**Offcut behind the offcut line:** 11850 cm²"),
            "{text}"
        );
    }

    let told = |extra: &Value| {
        let request = board.with(extra.clone());
        let report = request.cutting_report(&library, &board.layout).unwrap();
        let (job, _) = request.job(&library).unwrap();
        outcome_as_cut(&job, &board.layout, &report)
    };
    assert!(told(&plain).contains("of sheet-0 is kept as an offcut"));
    // Nor the advice to turn the sheet for a better one.
    assert!(!told(&cuts).contains("offcut"), "{}", told(&cuts));
    for extra in [&line, &both] {
        let text = told(extra);
        assert!(
            text.contains("when what the offcut line cuts off sheet-0 is kept"),
            "{text}"
        );
        assert!(
            !text.contains("kept as an offcut") && !text.contains("at the top"),
            "{text}"
        );
    }

    // The engine's own figures, by which layouts are compared, stay what they are.
    let metrics = |extra: &Value| {
        let report = (board.with(extra.clone()))
            .cutting_report(&library, &board.layout)
            .unwrap();
        serde_json::to_string(&report.validation).unwrap()
    };
    for extra in [&cuts, &line, &both] {
        assert_eq!(metrics(extra), metrics(&plain));
    }
}

/// The offcut line on top: the same strip that a plain quote credits, less the distance.
#[test]
fn an_offcut_line_on_top_and_in_steps_keeps_what_it_cuts_off() {
    let library = library();
    let mut board = Board::new(&library, [1500.0, 3000.0], json!({}));
    for column in 0..4 {
        assert!(board.put("flange", [10.0 + 330.0 * f64::from(column), 10.0], 0.0, 5.0));
    }
    assert!(board.put("plate", [10.0, 400.0], 0.0, 5.0));
    for shape in ["straight", "stepped"] {
        let extra = json!({"skeleton_cuts": {"pieces": 2}, "offcut_line": {"shape": shape}});
        let request = board.with(extra.clone());
        let report = request.cutting_report(&library, &board.layout).unwrap();
        let lines = report.offcut_lines.unwrap();
        let line = &lines[0];
        let area = line.pieces[0].area_mm2;
        let plan = report.skeleton_cuts.unwrap();
        assert!((report.metrics_as_cut.unwrap().trailing_offcut_area - area).abs() < 1e-6);
        // The used side is 605 mm high, so its middle is at 302.5.
        let sheet = &plan.sheets[0];
        assert!(sheet.cuts_mm.iter().flatten().all(|p| p[1] == 302.5));
        assert_eq!(sheet.piece_height_mm, 302.5);
        let quote = board.quote(extra);
        let credit = quote.costs.unwrap().offcut_credit;
        assert!((credit - 100.0 * area / 4_500_000.0).abs() < 1e-6);
        assert_eq!(
            still_joined(&board, &plan, Some(line), 0.25, 0.25),
            0,
            "{shape}"
        );
    }
}

#[test]
fn a_quote_counts_every_cut_and_its_pierce() {
    let library = library();
    let mut board = Board::new(&library, [1500.0, 1000.0], json!({}));
    assert!(board.put("plate", [600.0, 400.0], 0.0, 5.0));
    let (plain, with) = (
        board.quote(json!({})),
        board.quote(json!({"skeleton_cuts": {"pieces": 2}})),
    );
    let added = with.net_cut_length_mm - plain.net_cut_length_mm;
    assert!(
        (added - (1500.0 - 300.0 - 2.0 * 0.23)).abs() < 0.01,
        "{added}"
    );
    assert_eq!(with.total_pierces, plain.total_pierces + 2);
    let work = with.skeleton_cuts.unwrap();
    assert_eq!(work.cuts, 2);
    assert!((work.length_mm - added).abs() < 1e-6);
    let text = with.to_markdown();
    assert!(
        text.contains("**Skeleton cuts, counted above:** 2 cuts, 1.20 m"),
        "{text}"
    );
    assert!(!serde_json::to_string(&plain).unwrap().contains("skeleton"));
    assert!(!plain.to_markdown().contains("keleton"));
}

/// Sheets that are cut already keep their cuts in the price and the view: after the cut there
/// is no leftover either. They get no file and no word.
#[test]
fn a_sheet_that_is_already_cut_stays_cut_up() {
    let library = library();
    let mut board = Board::new(&library, [1500.0, 1000.0], json!({}));
    assert!(board.put("plate", [10.0, 10.0], 0.0, 5.0));
    board = board.sheet();
    assert!(board.put("plate", [10.0, 10.0], 0.0, 5.0));
    let extra = json!({"skeleton_cuts": {"pieces": 2}});
    let mut request = board.with(extra.clone());
    request
        .keep_cut_sheets(board.layout.clone(), vec!["sheet-0".into()])
        .unwrap();
    let report = request.cutting_report(&library, &board.layout).unwrap();
    let plan = report.skeleton_cuts.unwrap();
    assert!(plan.breaks_up("sheet-0") && plan.breaks_up("sheet-1"));
    let none = offcut::for_request(
        &request,
        &library,
        &board.layout,
        Some("sheet-0"),
        offcut::Options::default(),
    );
    assert!(none.unwrap().remnants.is_empty());
    let pricing = Pricing {
        sheet_cost: Some(100.0),
        credit_offcut: true,
        ..Pricing::default()
    };
    let quote = nestbolt_core::quote::for_request(&request, &library, &board.layout, &pricing);
    let quote = quote.unwrap();
    assert_eq!(quote.costs.unwrap().offcut_credit, 0.0);
    assert_eq!(quote.skeleton_cuts.unwrap().cuts, 2);
    let files = library.export_files(&request, &board.layout, None, None);
    let files = files.unwrap();
    assert!(files.iter().all(|f| f.name.starts_with("sheet-1")));
    let told = note(Some(&plan), &request.cut_sheets);
    assert!(
        told.contains("divide the scrap of sheet-1 into 2 pieces of up to 1500 × 500 mm"),
        "{told}"
    );
}

#[test]
fn sheets_without_cuts_and_defects_in_the_way_are_named() {
    let library = library();
    let board = |sheet: Value| {
        let mut board = Board::new(&library, [1000.0, 800.0], json!({"sheets": [sheet]}));
        assert!(board.put("plate", [10.0, 10.0], 0.0, 1.0));
        board.cuts(json!({"skeleton_cuts": {"pieces": 2}}))
    };
    let corners = json!([{"outer": [[0, 0], [1000, 0], [1000, 500], [600, 800], [0, 800]]}]);
    let own = board(json!({"width_mm": 1000, "height_mm": 800, "outline_mm": corners}));
    assert_eq!((own.no_cuts, own.count), (Some(NoCuts::Remnant), 0));
    // The rectangle that an earlier line left is a sheet like any other.
    let corners = json!([{"outer": [[0, 0], [1000, 0], [1000, 800], [0, 800]]}]);
    let left = board(json!({"width_mm": 1000, "height_mm": 800, "outline_mm": corners}));
    assert_eq!((left.no_cuts, left.count), (None, 1));
    // A crack across the line, and one beside it.
    let defect = |y: f64| json!([{"outer": [[700.0, y], [800.0, y], [800.0, y + 40.0]]}]);
    let damaged = |y| json!({"width_mm": 1000, "height_mm": 800, "defects_mm": defect(y)});
    let hit = board(damaged(390.0));
    assert!(hit.defect_in_the_way && hit.count == 2);
    assert!(!board(damaged(450.0)).defect_in_the_way);

    // One plate that fills the sheet but for a rim of less than the distance.
    let mut full = Board::new(&library, [300.4, 200.4], json!({}));
    assert!(full.put("plate", [0.2, 0.2], 0.0, 0.0));
    let cuts = full.cuts(json!({"skeleton_cuts": {"kerf_mm": 0.4}}));
    assert_eq!((cuts.no_cuts, cuts.count), (Some(NoCuts::NoScrap), 0));
}

#[test]
fn the_cuts_go_by_the_kerf_and_say_for_which_cut_they_are() {
    let library = library();
    let mut board = Board::new(&library, [1000.0, 800.0], json!({}));
    assert!(board.put("plate", [10.0, 10.0], 0.0, 1.0));
    let figures = |plan: &Plan| (plan.kerf_mm, plan.gap_mm, plan.kerf_range_mm);
    let near = |a: f64, b: f64| (a - b).abs() < 1e-12;
    let plan = board.plan(json!({"skeleton_cuts": {"pieces": 2}}));
    let (kerf, gap, [least, most]) = figures(&plan);
    // The least has the drawing's tolerance in it.
    assert!(kerf == 0.3 && near(gap, 0.225) && near(least, 0.23) && near(most, 0.45));
    let told = note(Some(&plan), &[]);
    assert!(
        told.contains("for a cut 0.3 mm wide and end 0.225 mm before the parts"),
        "{told}"
    );
    assert!(told.contains("if it is not 0.23 to 0.45 mm"), "{told}");
    for known in [
        json!({"lead_in": {"kerf_mm": 1.5, "length_mm": 4}}),
        json!({"common_line": {"kerf_mm": 1.5}}),
    ] {
        let with = |cuts: Value| {
            let mut extra = known.clone();
            (extra.as_object_mut().unwrap()).insert("skeleton_cuts".into(), cuts);
            extra
        };
        let plan = board.plan(with(json!({"pieces": 2})));
        assert_eq!(figures(&plan), (1.5, 1.125, [1.13, 2.25]), "{known}");
        // The same kerf may be said twice, another one would cut into the parts.
        board.plan(with(json!({"kerf_mm": 1.5})));
        let other = board.with(with(json!({"kerf_mm": 0.3})));
        let why = other.job(&library).unwrap_err().to_string();
        assert!(why.contains("must use the same kerf"), "{why}");
    }
    // A wide cut keeps the offcut line away as well, which would burn into the plate.
    let both = json!({"skeleton_cuts": {"kerf_mm": 3.0}, "offcut_line": {"gap_mm": 0.1}});
    let report = board.with(both).cutting_report(&library, &board.layout);
    assert_eq!(report.unwrap().offcut_lines.unwrap()[0].gap_mm, 3.0);
    // Tool paths name no kerf.
    let drawn = json!({"common_line": {"tool_paths": true}, "skeleton_cuts": {}});
    assert_eq!(board.plan(drawn).kerf_mm, 0.3);
}

/// An import with a coarse tolerance has polygons that lie well inside the drawn curves. The
/// cuts go by the curves, so that they neither enter a part nor stop too far before it.
#[test]
fn a_coarse_import_changes_neither_the_distance_nor_the_result() {
    let circle = r#"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="200mm" viewBox="0 0 200 200"><circle cx="100" cy="100" r="100"/></svg>"#;
    for tolerance in [0.005, 0.1, 0.5] {
        let options = Options {
            tolerance,
            ..Options::default()
        };
        let library = Library::import(&[("disc.svg".into(), circle.into())], &options).unwrap();
        let mut board = Board::new(&library, [1000.0, 800.0], json!({}));
        for column in 0..4 {
            assert!(board.put("disc", [20.0 + 230.0 * f64::from(column), 330.0], 0.0, 5.0));
        }
        let cuts = board.cuts(json!({"skeleton_cuts": {"pieces": 2}})).cuts_mm;
        assert_eq!(cuts.len(), 5, "{tolerance}");
        // The middle of the drawn circle in the part's own frame.
        let drawn = library.parts[0].outer.flatten(0.001).unwrap();
        let [x0, y0, x1, y1] = nestbolt_core::curves::bounds(&drawn);
        for (i, pair) in cuts.windows(2).enumerate() {
            let at = board.layout.placements[i].transform.translation;
            let [x, y] = [at[0] + (x0 + x1) / 2.0, at[1] + (y0 + y1) / 2.0];
            let half = (100.0_f64.powi(2) - (400.0 - y).powi(2)).sqrt();
            let gaps = [x - half - pair[0][1][0], pair[1][0][0] - x - half];
            for gap in gaps {
                assert!((0.224..0.24).contains(&gap), "{tolerance}: {gap}");
            }
        }
    }
}

/// An edge that no line meets can still lie within the distance: there is no cut along it.
#[test]
fn a_cut_does_not_run_along_an_edge_that_is_too_near() {
    let library = library();
    for (below, cut) in [(1.0, false), (2.2, false), (2.3, true)] {
        let mut board = Board::new(&library, [1000.0, 800.0], json!({}));
        assert!(board.put("plate", [300.0, 200.0 - below], 0.0, 1.0));
        let cuts = board.cuts(json!({"skeleton_cuts": {"pieces": 2, "kerf_mm": 3}}));
        let along = |c: &[Point; 2]| c[0][0] <= 350.0 && c[1][0] >= 550.0;
        assert_eq!(cuts.cuts_mm.iter().any(along), cut, "{below}");
        assert_eq!(cuts.count, if cut { 1 } else { 2 });
    }
}

/// Drawings of finger joints have loops that touch themselves. The import closes them in the
/// polygon, and the drawn curve is no outline to the geometry kernel: the cuts are made all
/// the same.
#[test]
fn an_outline_that_touches_itself_does_not_stop_the_nest() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
<path d="M0 0H100C99.9 0 100 0.1 100 0V100H0Z"/></svg>"#;
    for tolerance in [0.005, 0.01, 0.1] {
        let options = Options {
            tolerance,
            ..Options::default()
        };
        let library = Library::import(&[("joint.svg".into(), svg.into())], &options).unwrap();
        let mut board = Board::new(&library, [400.0, 300.0], json!({}));
        assert!(board.put("joint", [20.0, 110.0], 0.0, 1.0));
        let plan = board.plan(json!({"skeleton_cuts": {"pieces": 2}}));
        let coarse = note(Some(&plan), &[]).contains("tolerance is too coarse");
        assert_eq!(
            coarse,
            tolerance > 0.075,
            "0.225 and the tolerance against 0.3"
        );
        let cuts = &plan.sheets[0];
        assert_eq!(cuts.count, 2, "{tolerance}");
        let gap = 20.0 - cuts.cuts_mm[0][1][0];
        assert!((0.22..0.34).contains(&gap), "{tolerance}: {gap}");
    }
}

/// The search compares layouts by the validator's own figures, with the cuts or without them.
#[test]
fn the_cuts_change_no_nest() {
    let library = library();
    let parts: Vec<_> = (library.parts.iter().filter(|p| !p.id.starts_with("frame")))
        .map(|p| json!({"id": p.id, "quantity": 5}))
        .collect();
    let nest = |extra: Value| {
        let mut whole = json!({"parts": parts, "sheets": [{"width_mm": 1200, "height_mm": 2000}], "spacing_mm": 4});
        (whole.as_object_mut().unwrap()).extend(extra.as_object().unwrap().clone());
        let request: Request = serde_json::from_value(whole).unwrap();
        let options = nestbolt_core::sheets::Options {
            seconds: 0.3,
            timing: nestbolt_core::clock::Timing::Work,
            time_limit: Some(300.0),
            ..Default::default()
        };
        let prepared = request.prepare(&library).unwrap();
        let (found, _) = prepared.optimize_best(options, 3, |_| {}).unwrap();
        assert!(found.repeatable);
        serde_json::to_string(&(found.layout, found.validation)).unwrap()
    };
    let plain = nest(json!({}));
    assert_eq!(nest(json!({"skeleton_cuts": {}})), plain);
    assert_eq!(nest(json!({"skeleton_cuts": {}, "offcut_line": {}})), plain);
}

#[test]
fn wrong_settings_are_refused() {
    let library = library();
    let refused = |cuts: Value| {
        let request =
            Board::new(&library, [500.0, 500.0], json!({})).with(json!({"skeleton_cuts": cuts}));
        request.job(&library).unwrap_err().to_string()
    };
    for pieces in [0, 1, 51] {
        let why = refused(json!({"pieces": pieces}));
        assert!(why.contains("pieces must be from 2 to 50"), "{why}");
    }
    for kerf in [0.0, 0.04, -1.0, 20.1] {
        let why = refused(json!({"kerf_mm": kerf}));
        assert!(why.contains("need a kerf_mm from 0.05 to 20 mm"), "{why}");
    }
    let known = |v: Value| serde_json::from_value::<nestbolt_core::skeleton_cuts::Options>(v);
    assert!(known(json!({"direction": "across"})).is_err() && known(json!({"cuts": 3})).is_err());

    let project = include_str!("fixtures/roundtrip.lbrn2");
    let library =
        Library::import(&[("p.lbrn2".into(), project.into())], &Options::default()).unwrap();
    let request = |extra: Value| {
        let mut whole =
            json!({"sheets": [{"width_mm": 300, "height_mm": 400}], "skeleton_cuts": {}});
        (whole.as_object_mut().unwrap()).extend(extra.as_object().unwrap().clone());
        serde_json::from_value::<Request>(whole).unwrap()
    };
    let why = request(json!({})).job(&library).unwrap_err().to_string();
    assert!(why.contains("add them in LightBurn"), "{why}");
    let led = request(json!({"lead_in": {"kerf_mm": 0.2}}));
    assert!(led.job(&library).is_ok());

    // An engraving layer of that name would be cut, or the cuts engraved.
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="100mm" height="80mm" viewBox="0 0 100 80">
<g inkscape:groupmode="layer" inkscape:label="CUT"><path d="M0 0H100V80H0Z"/></g>
<g inkscape:groupmode="layer" inkscape:label="Skeleton"><path d="M10 10H50" stroke="black"/></g></svg>"#;
    let options = Options {
        engrave_layers: Some(vec!["Skeleton".into()]),
        ..Options::default()
    };
    let library = Library::import(&[("plate.svg".into(), svg.into())], &options).unwrap();
    let why = request(json!({})).job(&library).unwrap_err().to_string();
    assert!(why.contains("rename the engraving layer"), "{why}");
}
