//! The drawing of a sheet on paper: its pieces with the numbers of their parts on
//! them or beside them. Lengths are millimetres on paper with Y down, where nothing
//! else is said.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use super::{CAP, escape, text_width};
use crate::curves::{Affine, Point, bounds, contains};
use crate::export::num;
use crate::label::{Ground, Spot, Text, UPRIGHT, spot};

/// Room around a sheet for its sizes and for the numbers of its smallest pieces.
const BAND: f64 = 7.0;
/// How high the digits on a piece are if there is room, how high at least where a
/// piece has room for them upright, and at least at all: less is not read at arm's
/// length. A number beside its piece has the middle one of these heights.
const NUMBER: [f64; 3] = [5.0, 2.4, 2.0];
/// How high they are at least where there is no room beside the piece either.
const TINY: f64 = 1.2;
/// The longest way to a number beside a piece, by the height that the number could
/// have on the piece: a short line is better than small type, and small type is
/// better than a long line.
const WAYS: [(f64, f64); 3] = [(1.5, 8.0), (TINY, 20.0), (0.0, FAR)];
/// The room around a text on paper, per height of its largest letters.
const AIR: f64 = 0.2;
/// The longest way of all from a piece to its number.
const FAR: f64 = 45.0;
/// The side of the squares in which free paper is counted.
const CELL: f64 = 0.5;

/// A part as the drawings show it.
pub(super) struct Shape {
    /// Its outlines and then its holes in its own frame (mm, Y up), with no more points
    /// than paper shows.
    pub rings: Vec<Vec<Point>>,
    pub outlines: usize,
    /// Of its largest drawing.
    pub scale: f64,
    pub number: u32,
    pub name: String,
    pub size: String,
}

/// A sheet and what is on it, in its own frame (mm, Y up).
pub(super) struct Sheet {
    pub size: [f64; 2],
    /// What its sides are called.
    pub sides: [String; 2],
    /// The outline of a leftover; none for a plain sheet.
    pub outline: Vec<Vec<Point>>,
    /// Areas and what is written on them.
    pub defects: Vec<(Vec<Vec<Point>>, String)>,
    pub leftovers: Vec<(Vec<Vec<Point>>, String)>,
    /// How far up its pieces and defects reach.
    pub used: f64,
    /// The part's place in the list of shapes, and where the piece lies.
    pub pieces: Vec<(usize, Affine)>,
}

pub(super) struct Map {
    /// An `<svg>` element.
    pub svg: String,
    /// Pieces without a number, by the place of their part in the list.
    pub missed: BTreeMap<usize, u32>,
    /// Whether a leftover is drawn shorter than it is.
    pub short: bool,
}

impl Sheet {
    /// Millimetres on paper per millimetre of the sheet when it is drawn in a box, and
    /// how much of its height is drawn: a long leftover is cut short where the
    /// pieces get larger that way.
    pub fn fit(&self, paper: [f64; 2]) -> (f64, f64) {
        /// The end of a leftover that is not drawn in full.
        const END: f64 = 14.0;
        let room = paper.map(|v| v - 2.0 * BAND);
        let [wide, whole] = [room[0] / self.size[0], room[1] / self.size[1]];
        let part = wide.min((room[1] - END) / self.used);
        if self.outline.is_empty() && !self.leftovers.is_empty() && part > 1.15 * wide.min(whole) {
            return (part, (self.used + END / part).min(self.size[1]));
        }
        (wide.min(whole), self.size[1])
    }
}

/// A ring without the points that a drawing with this tolerance does not need.
pub(super) fn coarse(ring: &[Point], tolerance: f64) -> Vec<Point> {
    let away = |p: Point, q: Point| (p[0] - q[0]).hypot(p[1] - q[1]);
    let Some(&first) = ring.first() else {
        return vec![];
    };
    let far = (0..ring.len())
        .max_by(|&i, &j| away(ring[i], first).total_cmp(&away(ring[j], first)))
        .expect("a point");
    let mut keep = vec![false; ring.len()];
    (keep[0], keep[far]) = (true, true);
    let mut spans = vec![(0, far), (far, ring.len())];
    while let Some((from, to)) = spans.pop() {
        let (a, b) = (ring[from], ring[to % ring.len()]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let length = d[0] * d[0] + d[1] * d[1];
        let off = |p: Point| {
            let along = (p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1];
            let t = (along / length).clamp(0.0, 1.0);
            let t = if t.is_nan() { 0.0 } else { t };
            away(p, [a[0] + t * d[0], a[1] + t * d[1]])
        };
        let worst = (from + 1..to)
            .map(|i| (off(ring[i]), i))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, i)) = worst.filter(|w| w.0 > tolerance) {
            keep[i] = true;
            spans.extend([(from, i), (i, to)]);
        }
    }
    let kept = ring.iter().zip(keep).filter(|(_, keep)| *keep);
    kept.map(|(p, _)| *p).collect()
}

/// Rings as path data, to a hundredth of what the paper shows.
pub(super) fn path(rings: &[Vec<Point>], scale: f64) -> String {
    let step = 10f64.powf((-2.0 - scale.log10()).floor());
    let round = |v: f64| num((v / step).round() * step);
    let mut d = String::new();
    for ring in rings {
        for (i, p) in ring.iter().enumerate() {
            let command = if i == 0 { 'M' } else { 'L' };
            write!(d, "{command}{} {}", round(p[0]), round(p[1])).expect("string write");
        }
        d.push('Z');
    }
    d
}

/// The attribute that places a piece.
pub(super) fn matrix(a: &Affine) -> String {
    let values = [a.m[0][0], a.m[1][0], a.m[0][1], a.m[1][1], a.t[0], a.t[1]];
    format!("matrix({})", values.map(num).join(" "))
}

/// A text around the middle of its box, per height of its largest letters.
struct Words {
    runs: Vec<Run>,
    size: [f64; 2],
}

struct Run {
    /// Left end and baseline.
    at: Point,
    height: f64,
    text: String,
    bold: bool,
}

impl Words {
    fn number(text: &str) -> Self {
        Self::line(&[(text, 1.0)], true)
    }

    /// Under each other, each with its letters' height and the space above it. The
    /// first is the number.
    fn stacked(lines: &[(&str, f64, f64)]) -> Self {
        let width = |i: usize| text_width(lines[i].0, i == 0) * lines[i].1 / CAP;
        let size = [
            (0..lines.len()).map(width).fold(0.0, f64::max),
            lines.iter().map(|l| l.1 + l.2).sum(),
        ];
        let mut y = -size[1] / 2.0;
        let run = |(i, (text, height, above)): (usize, &(&str, f64, f64))| {
            y += above + height;
            Run {
                at: [-width(i) / 2.0, y],
                height: *height,
                text: (*text).to_owned(),
                bold: i == 0,
            }
        };
        Self {
            runs: lines.iter().enumerate().map(run).collect(),
            size,
        }
    }

    /// After each other, each with its letters' height; the first is the number.
    fn line(words: &[(&str, f64)], numbered: bool) -> Self {
        const SPACE: f64 = 0.55;
        let bold = |i: usize| numbered && i == 0;
        let width = |i: usize| text_width(words[i].0, bold(i)) * words[i].1 / CAP;
        let total = (0..words.len()).map(|i| width(i) + SPACE).sum::<f64>() - SPACE;
        let mut x = -total / 2.0;
        let run = |(i, (text, height)): (usize, &(&str, f64))| {
            let at = [x, 0.5];
            x += width(i) + SPACE;
            Run {
                at,
                height: *height,
                text: (*text).to_owned(),
                bold: bold(i),
            }
        };
        Self {
            runs: words.iter().enumerate().map(run).collect(),
            size: [total, 1.0],
        }
    }

    /// Write it at a place: level, or from the bottom up.
    fn write(&self, at: &Spot, out: &mut String) {
        let [cx, cy] = at.center;
        let turn = if at.angle == 0.0 {
            String::new()
        } else {
            format!(" transform=\"rotate(-90 {} {})\"", short(cx), short(cy))
        };
        for run in &self.runs {
            // By its middle, where the width of an unknown font matters least.
            let middle = run.at[0] + text_width(&run.text, run.bold) * run.height / CAP / 2.0;
            writeln!(
                out,
                "<text x=\"{}\" y=\"{}\" font-size=\"{}\"{}{turn}>{}</text>",
                short(cx + middle * at.height),
                short(cy + run.at[1] * at.height),
                short(run.height * at.height / CAP),
                if run.bold { " class=\"n\"" } else { "" },
                escape(&run.text)
            )
            .expect("string write");
        }
    }

    /// The box it covers there.
    fn area(&self, at: &Spot) -> [f64; 4] {
        let [w, h] = self.size.map(|v| v * at.height);
        around(at.center, if at.angle == 0.0 { [w, h] } else { [h, w] })
    }
}

/// Hundredths of a millimetre are finer than any printer.
fn short(v: f64) -> String {
    num((v * 100.0).round() / 100.0)
}

fn edges(rings: &[Vec<Point>]) -> impl Iterator<Item = (Point, Point)> {
    (rings.iter()).flat_map(|r| (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])))
}

/// Which squares of the paper are free.
struct Paper {
    cols: usize,
    rows: usize,
    pieces: Vec<bool>,
    numbers: Vec<bool>,
    /// How many squares of pieces there are to the left of and above each corner.
    sums: Vec<u32>,
}

impl Paper {
    fn new([w, h]: [f64; 2]) -> Self {
        let (cols, rows) = ((w / CELL).ceil() as usize, (h / CELL).ceil() as usize);
        Self {
            cols,
            rows,
            pieces: vec![false; cols * rows],
            numbers: vec![false; cols * rows],
            sums: vec![],
        }
    }

    fn index(&self, p: Point) -> Option<usize> {
        let (x, y) = (p[0] / CELL, p[1] / CELL);
        let inside = x >= 0.0 && y >= 0.0 && x < self.cols as f64 && y < self.rows as f64;
        inside.then(|| y as usize * self.cols + x as usize)
    }

    /// Keep numbers off the edges of these rings.
    fn edges(&mut self, rings: &[Vec<Point>]) {
        for (a, b) in edges(rings) {
            let steps = ((b[0] - a[0]).hypot(b[1] - a[1]) / CELL * 2.0)
                .ceil()
                .max(1.0);
            for i in 0..=steps as usize {
                let t = i as f64 / steps;
                let at = self.index([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
                at.into_iter().for_each(|i| self.pieces[i] = true);
            }
        }
    }

    /// Cover what lies between these rings, and their edges.
    fn cover(&mut self, rings: &[Vec<Point>]) {
        self.edges(rings);
        let mut crossings = vec![vec![]; self.rows];
        for (a, b) in edges(rings) {
            let (low, high) = if a[1] < b[1] { (a, b) } else { (b, a) };
            let row = |y: f64| (y / CELL - 0.5).ceil().clamp(0.0, self.rows as f64) as usize;
            let (from, to) = (row(low[1]), row(high[1]));
            for (r, crossings) in crossings.iter_mut().enumerate().take(to).skip(from) {
                let y = (r as f64 + 0.5) * CELL;
                let t = (y - low[1]) / (high[1] - low[1]);
                crossings.push(low[0] + t * (high[0] - low[0]));
            }
        }
        for (r, mut row) in crossings.into_iter().enumerate() {
            row.sort_by(f64::total_cmp);
            for [from, to] in row.as_chunks::<2>().0 {
                let col = |x: f64| (x / CELL - 0.5).ceil().clamp(0.0, self.cols as f64) as usize;
                self.pieces[r * self.cols + col(*from)..r * self.cols + col(*to)].fill(true);
            }
        }
    }

    fn count(&mut self) {
        let wide = self.cols + 1;
        self.sums = vec![0; wide * (self.rows + 1)];
        for r in 0..self.rows {
            let mut row = 0;
            for c in 0..self.cols {
                row += u32::from(self.pieces[r * self.cols + c]);
                self.sums[(r + 1) * wide + c + 1] = self.sums[r * wide + c + 1] + row;
            }
        }
    }

    /// The squares under a box, if it is on the paper.
    fn cells(&self, [x0, y0, x1, y1]: [f64; 4]) -> Option<[usize; 4]> {
        let on = 0.0 <= x0 && x0 <= x1 && 0.0 <= y0 && y0 <= y1;
        let [c1, r1] = [x1, y1].map(|v| (v / CELL).ceil() as usize);
        (on && c1 <= self.cols && r1 <= self.rows)
            .then(|| [(x0 / CELL) as usize, (y0 / CELL) as usize, c1, r1])
    }

    fn numbered(&self, [c0, r0, c1, r1]: [usize; 4]) -> bool {
        (r0..r1).any(|r| self.numbers[r * self.cols + c0..r * self.cols + c1].contains(&true))
    }

    fn free(&self, area: [f64; 4]) -> bool {
        let Some(cells @ [c0, r0, c1, r1]) = self.cells(area) else {
            return false;
        };
        let sum = |c: usize, r: usize| self.sums[r * (self.cols + 1) + c];
        sum(c1, r1) + sum(c0, r0) == sum(c0, r1) + sum(c1, r0) && !self.numbered(cells)
    }

    /// Keep other numbers off this box.
    fn number(&mut self, [x0, y0, x1, y1]: [f64; 4]) {
        let (w, h) = (self.cols as f64 * CELL, self.rows as f64 * CELL);
        let on = [x0.max(0.0), y0.max(0.0), x1.min(w), y1.min(h)];
        if let Some([c0, r0, c1, r1]) = self.cells(on) {
            (r0..r1).for_each(|r| self.numbers[r * self.cols + c0..r * self.cols + c1].fill(true));
        }
    }

    /// Keep numbers and other lines off a line, but for its start.
    fn line(&mut self, a: Point, b: Point) {
        let steps = ((b[0] - a[0]).hypot(b[1] - a[1]) / CELL).ceil().max(1.0);
        for i in 1..steps as usize {
            let t = i as f64 / steps;
            let at = self.index([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
            at.into_iter().for_each(|i| self.numbers[i] = true);
        }
    }

    /// How far a line runs over pieces, or none if it meets a number.
    fn over(&self, a: Point, b: Point) -> Option<f64> {
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        let steps = (length / CELL).ceil().max(1.0);
        let mut covered = 0.0;
        for i in 0..steps as usize {
            let t = i as f64 / steps;
            let Some(i) = self.index([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]) else {
                continue;
            };
            if self.numbers[i] {
                return None;
            }
            covered += f64::from(u8::from(self.pieces[i])) * length / steps;
        }
        Some(covered)
    }
}

/// The box of a text of `size` around its middle.
fn around(center: Point, size: [f64; 2]) -> [f64; 4] {
    let [w, h] = size.map(|s| s / 2.0);
    [center[0] - w, center[1] - h, center[0] + w, center[1] + h]
}

/// What can be written on a piece, the fullest first.
struct Writing {
    words: Words,
    directions: &'static [f64],
    /// The largest and the smallest height of its number.
    height: f64,
    least: f64,
    place: Place,
}

/// Where a text on a piece may lie.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    /// On its material only.
    Material,
    /// In one of its holes too, if there is no other piece in them.
    Hole,
    /// Over the edges of those holes too.
    Over,
}

fn writings(shape: &Shape) -> Vec<Writing> {
    const LEVEL: &[f64] = &[0.0];
    const ANY: &[f64] = &[0.0, UPRIGHT];
    let number = shape.number.to_string();
    let (n, name, size) = (number.as_str(), shape.name.as_str(), shape.size.as_str());
    let [high, readable, least] = NUMBER;
    // The name in one line, or in two where they are the most alike.
    let half = text_width(name, false) / 2.0;
    let middle = (name.match_indices(' '))
        .map(|(i, _)| ((text_width(&name[..i], false) - half).abs(), i))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|_| half > 3.0);
    let mut names = vec![vec![name]];
    names.extend(middle.map(|(_, i)| vec![&name[..i], &name[i + 1..]]));
    let mut all = vec![];
    for with_size in [true, false] {
        for name in &names {
            let mut lines = vec![(n, 1.0, 0.0)];
            lines.extend((name.iter().enumerate()).map(|(i, l)| (*l, 0.42, [0.34, 0.2][i])));
            lines.extend(with_size.then_some((size, 0.38, 0.26)));
            all.push(Writing {
                words: Words::stacked(&lines),
                directions: LEVEL,
                height: high,
                least: 0.85 * high,
                place: Place::Material,
            });
        }
        let mut words = vec![(n, 1.0), (name, 0.78)];
        words.extend(with_size.then_some((size, 0.72)));
        all.push(Writing {
            words: Words::line(&words, true),
            directions: ANY,
            height: 0.64 * high,
            least: 0.46 * high,
            place: Place::Material,
        });
    }
    let upright = &ANY[1..];
    for (least, directions, place) in [
        (0.8 * high, LEVEL, Place::Material),
        (0.8 * high, LEVEL, Place::Hole),
        (readable, LEVEL, Place::Material),
        (readable, LEVEL, Place::Hole),
        (least, LEVEL, Place::Material),
        (readable, upright, Place::Material),
        (readable, LEVEL, Place::Over),
        (least, LEVEL, Place::Hole),
        (least, upright, Place::Material),
    ] {
        all.push(Writing {
            words: Words::number(n),
            directions,
            height: high,
            least,
            place,
        });
    }
    all
}

/// What a text may lie on, of a piece with these rings, its outlines first.
fn ground(rings: Vec<Vec<Point>>, outlines: usize, place: Place) -> Ground {
    let mut ground = Ground {
        rings,
        ..Default::default()
    };
    if place != Place::Material {
        ground.lines = ground.rings.split_off(outlines);
        ground
            .lines
            .iter_mut()
            .for_each(|hole| hole.extend(hole.first().copied()));
    }
    if place == Place::Over {
        ground.lines.clear();
    }
    ground
}

/// A text for beside what it is about.
struct Beside {
    words: Words,
    /// Where it would go if it had room there, and how high it would be.
    at: Spot,
    part: Option<usize>,
}

/// Draw a sheet into a box on paper.
pub(super) fn draw(sheet: &Sheet, shapes: &[Shape], paper: [f64; 2]) -> Map {
    let (s, shown) = sheet.fit(paper);
    let [w, h] = [sheet.size[0], shown].map(|v| v * s);
    let size = [paper[0], h + 2.0 * BAND];
    let to_paper = Affine {
        m: [[s, 0.0], [0.0, -s]],
        t: [(size[0] - w) / 2.0, BAND + h],
    };
    let [left, bottom] = to_paper.t;
    let mut free = Paper::new(size);
    let mut svg = format!(
        "<svg class=\"map\" viewBox=\"0 0 {0} {1}\" width=\"{0}mm\" height=\"{1}mm\">\n",
        short(size[0]),
        short(size[1])
    );
    let line = |svg: &mut String, class: &str, rings: &[Vec<Point>]| {
        let d = path(&placed(rings, &to_paper), 1.0);
        writeln!(svg, "<path class=\"{class}\" d=\"{d}\"/>").expect("string write");
    };
    let (mut texts, mut beside) = (String::new(), vec![]);
    let areas = (sheet.leftovers.iter().map(|a| ("leftover", a)))
        .chain(sheet.defects.iter().map(|a| ("defect", a)));
    for (class, (rings, text)) in areas {
        let mut rings = rings.clone();
        rings
            .iter_mut()
            .flatten()
            .for_each(|p| p[1] = p[1].min(shown));
        line(&mut svg, class, &rings);
        let words = Words::line(&[(text, 1.0)], false);
        let ground = Ground {
            rings: placed(&rings, &to_paper),
            ..Default::default()
        };
        let wanted = Text {
            size: words.size,
            air: AIR,
            height: 0.6 * NUMBER[0],
            least: NUMBER[2],
        };
        if let Some(at) = spot(&ground, &[0.0, UPRIGHT], &wanted) {
            free.number(words.area(&at));
            words.write(&at, &mut texts);
        } else {
            beside.push(Beside {
                at: middle(&ground, &words),
                words,
                part: None,
            });
        }
        if class == "defect" {
            free.cover(&ground.rings);
        }
    }
    writeln!(
        svg,
        "<g class=\"piece\" transform=\"{}\" stroke-width=\"{}\">",
        matrix(&to_paper),
        num(0.25 / s)
    )
    .expect("string write");
    let filled = filled(sheet, shapes);
    // Copies that are turned alike have their number in the same place.
    let mut found = HashMap::<(usize, bool, [i64; 4]), Option<(usize, Spot)>>::new();
    let mut writing = HashMap::<usize, Vec<Writing>>::new();
    for ((part, a), filled) in sheet.pieces.iter().zip(filled) {
        writeln!(svg, "<use href=\"#p{part}\" transform=\"{}\"/>", matrix(a))
            .expect("string write");
        let there = a.then(to_paper);
        let shape = &shapes[*part];
        let [[m0, m1], [m2, m3]] = a.m;
        let turn = [m0, m1, m2, m3].map(|v| (v * 1e6).round() as i64);
        let ways = writing.entry(*part).or_insert_with(|| writings(shape));
        let place = *found.entry((*part, filled, turn)).or_insert_with(|| {
            let turned = Affine {
                m: there.m,
                t: [0.0; 2],
            };
            let grounds = [Place::Material, Place::Hole, Place::Over]
                .map(|p| (p, ground(placed(&shape.rings, &turned), shape.outlines, p)));
            (ways.iter().enumerate()).find_map(|(i, w)| {
                let text = Text {
                    size: w.words.size,
                    air: AIR,
                    height: w.height,
                    least: w.least,
                };
                let (_, ground) = grounds.iter().find(|(p, _)| *p == w.place)?;
                let possible = w.place == Place::Material || !filled;
                Some((i, possible.then(|| spot(ground, w.directions, &text))??))
            })
        });
        let rings = placed(&shape.rings, &there);
        free.cover(&rings);
        if let Some((i, mut at)) = place {
            at.center = [at.center[0] + there.t[0], at.center[1] + there.t[1]];
            free.number(ways[i].words.area(&at));
            ways[i].words.write(&at, &mut texts);
        } else {
            let words = Words::number(&shape.number.to_string());
            let ground = ground(rings, shape.outlines, Place::Material);
            beside.push(Beside {
                at: middle(&ground, &words),
                words,
                part: Some(*part),
            });
        }
    }
    svg.push_str("</g>\n");
    let [x, y] = sheet.size;
    let whole = vec![[0.0, 0.0], [x, 0.0], [x, y], [0.0, y]];
    free.edges(&placed(&sheet.outline, &to_paper));
    free.edges(&placed(std::slice::from_ref(&whole), &to_paper));
    if !sheet.outline.is_empty() {
        line(&mut svg, "around", &[whole]);
        line(&mut svg, "sheet", &sheet.outline);
    } else if shown == y {
        line(&mut svg, "sheet", &[whole]);
    } else {
        // Its end is open, with the zigzag of a drawing that leaves out a length: at the
        // side, since the leftover has its size in the middle, and not through its edge.
        let (top, right, zigzag) = (BAND, left + w, left + w * 5.0 / 6.0);
        let points = [
            [left, bottom],
            [right, bottom],
            [right, top],
            [zigzag + 3.0, top],
            [zigzag + 1.0, top - 2.5],
            [zigzag - 1.0, top + 2.5],
            [zigzag - 3.0, top],
            [left, top],
        ];
        writeln!(
            svg,
            "<path class=\"gap\" d=\"M{} {top}h6\"/>\n<path class=\"sheet\" d=\"{}\"/>",
            short(zigzag - 3.0),
            path(&[points.to_vec()], 1.0)
        )
        .expect("string write");
    }
    // The sizes of the sheet along two of its sides.
    let sides = [
        ([left + w / 2.0, bottom + BAND - 3.0], 0.0),
        ([left - BAND + 3.0, bottom - h / 2.0], UPRIGHT),
    ];
    for (text, (center, angle)) in sheet.sides.iter().zip(sides) {
        let words = Words::line(&[(text, 1.0)], false);
        let at = Spot {
            center,
            angle,
            height: 2.4,
        };
        free.number(words.area(&at));
        words.write(&at, &mut texts);
    }
    free.count();
    let missed = write_beside(beside, &mut free, &mut svg, &mut texts);
    svg += "<g class=\"text\">\n";
    svg += &texts;
    svg += "</g>\n</svg>\n";
    Map {
        svg,
        missed,
        short: shown < y,
    }
}

/// Whether another piece lies in a hole of each piece.
fn filled(sheet: &Sheet, shapes: &[Shape]) -> Vec<bool> {
    let lie: Vec<(Vec<Vec<Point>>, [f64; 4])> = (sheet.pieces.iter())
        .map(|(part, a)| {
            let rings = placed(&shapes[*part].rings, a);
            let bounds = bounds(&rings.concat());
            (rings, bounds)
        })
        .collect();
    let within =
        |a: &[f64; 4], b: &[f64; 4]| a[0] >= b[0] && a[1] >= b[1] && a[2] <= b[2] && a[3] <= b[3];
    (sheet.pieces.iter().zip(&lie))
        .map(|((part, _), (rings, around))| {
            let holes = &rings[shapes[*part].outlines..];
            !holes.is_empty()
                && lie.iter().any(|(other, bounds)| {
                    within(bounds, around)
                        && !std::ptr::eq(other, rings)
                        && holes.iter().any(|h| contains(h, other[0][0]))
                })
        })
        .collect()
}

fn placed(rings: &[Vec<Point>], a: &Affine) -> Vec<Vec<Point>> {
    (rings.iter())
        .map(|r| r.iter().map(|p| a.apply(*p)).collect())
        .collect()
}

/// Where a text on a piece would be the largest, however small. On a hair-thin piece
/// it is the middle of the longest edge.
fn middle(ground: &Ground, words: &Words) -> Spot {
    let text = Text {
        size: words.size,
        air: 0.0,
        height: NUMBER[2],
        least: 0.2,
    };
    spot(ground, &[0.0], &text).unwrap_or_else(|| {
        let length = |(a, b): &(Point, Point)| (b[0] - a[0]).hypot(b[1] - a[1]);
        let longest = edges(&ground.rings).max_by(|a, b| length(a).total_cmp(&length(b)));
        let (a, b) = longest.unwrap_or_default();
        Spot {
            center: [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
            angle: 0.0,
            height: 0.0,
        }
    })
}

/// Write each text on free paper with a short line to what it is about, or small on
/// it. What remains are the pieces with no room for either.
fn write_beside(
    beside: Vec<Beside>,
    free: &mut Paper,
    svg: &mut String,
    texts: &mut String,
) -> BTreeMap<usize, u32> {
    let mut missed = BTreeMap::new();
    // Where one piece finds no free paper, its neighbours find none either.
    let mut full = HashSet::new();
    let steps = FAR as i32;
    let mut ways: Vec<(f64, Point)> = (-steps..=steps)
        .flat_map(|x| (-steps..=steps).map(move |y| [f64::from(x), f64::from(y)]))
        .map(|by| (by[0].hypot(by[1]), by))
        .filter(|way| way.0 <= FAR)
        .collect();
    ways.sort_by(|a, b| a.0.total_cmp(&b.0));
    svg.push_str("<g class=\"to\">\n");
    for Beside { words, at, part } in beside {
        let from = at.center;
        let height = NUMBER[1];
        let size = words.size.map(|v| v * height + 1.2);
        let limit = WAYS.iter().find(|w| at.height >= w.0).map_or(FAR, |w| w.1);
        let near = [from[0] / 2.0, from[1] / 2.0, limit].map(|v| v as i32);
        let limit = if full.contains(&near) { 0.0 } else { limit };
        let mut best: Option<(f64, Point, Point)> = None;
        for (far, by) in ways.iter().take_while(|w| w.0 <= limit) {
            if best.is_some_and(|b| b.0 <= *far) {
                break;
            }
            let center = [from[0] + by[0], from[1] + by[1]];
            let area = around(center, size);
            if !free.free(area) {
                continue;
            }
            let end = [
                from[0].clamp(area[0], area[2]),
                from[1].clamp(area[1], area[3]),
            ];
            // Rather a longer way than one over other pieces.
            if let Some(over) = free.over(from, end) {
                let cost = far + 1.5 * over;
                if cost <= limit && best.is_none_or(|b| cost < b.0) {
                    best = Some((cost, center, end));
                }
            }
        }
        if let Some((_, center, end)) = best {
            let [x0, y0, x1, y1] = [from[0], from[1], end[0], end[1]].map(short);
            writeln!(
                svg,
                "<path d=\"M{x0} {y0}L{x1} {y1}\"/><circle cx=\"{x0}\" cy=\"{y0}\" r=\".4\"/>"
            )
            .expect("string write");
            free.line(from, end);
            let at = Spot {
                center,
                angle: 0.0,
                height,
            };
            free.number(around(center, size));
            words.write(&at, texts);
            continue;
        }
        full.insert(near);
        let room = at.height;
        let at = Spot {
            height: room.max(TINY),
            ..at
        };
        let area = words.area(&at);
        // On its piece it is in nobody's way, unless it is larger than that.
        let clear = || free.cells(area).is_some_and(|c| !free.numbered(c));
        let fits = room >= TINY || 1.5 * room >= TINY && clear();
        if let (false, Some(part)) = (fits, part) {
            *missed.entry(part).or_default() += 1;
        } else {
            free.number(area);
            words.write(&at, texts);
        }
    }
    svg.push_str("</g>\n");
    missed
}
