//! The job sheet: what to fetch, which piece is which and what to know before
//! cutting, as one HTML file to print.
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use nestbolt_validator::{Polygon, job::Layout};

use super::cutting::Checked;
use super::labels::some_parts;
use super::outcome::near_own_edges;
use super::*;
use crate::curves::{Affine, Point};
use crate::offcut;

mod map;

use map::{Map, Shape, Sheet, coarse, draw, matrix, path};

/// The unit of the sizes on a job sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LengthUnit {
    #[default]
    Mm,
    In,
}

impl LengthUnit {
    /// Tenths of a millimetre or thousandths of an inch.
    fn number(self, mm: f64) -> String {
        match self {
            Self::Mm => ((mm * 10.0).round() / 10.0).to_string(),
            Self::In => ((mm / 25.4 * 1000.0).round() / 1000.0).to_string(),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Mm => "mm",
            Self::In => "in",
        }
    }

    fn size(self, width: f64, height: f64) -> String {
        format!("{} × {}", self.number(width), self.number(height))
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct JobSheetOptions {
    /// The unit of all sizes.
    pub unit: LengthUnit,
    /// The names of each sheet's cut files, by the sheet's id in the layout. A sheet
    /// without any here names none.
    pub files: BTreeMap<String, Vec<String>>,
}

/// How the papers beside the cut files are written.
#[derive(Clone, Copy, Debug, Default)]
pub struct PaperOptions {
    /// The unit of the sizes on the job sheet.
    pub unit: LengthUnit,
    /// For the table of parts; see [`Library::parts_csv`].
    pub decimal_comma: bool,
}

/// Height of capitals and digits per font size, alike in the fonts of the page.
const CAP: f64 = 0.716;

/// About how wide a text is, per its font size.
fn text_width(text: &str, bold: bool) -> f64 {
    let width = |c: char| match c {
        'i' | 'j' | 'l' | '\'' | '|' => 0.24,
        ' ' | '.' | ',' | ':' | ';' | '!' | 'f' | 't' | 'I' | '/' | '\\' | '[' | ']' => 0.28,
        'r' | '-' | '(' | ')' => 0.34,
        'm' | 'w' | 'M' | 'W' | '%' | '@' => 0.88,
        c if c >= '\u{1100}' => 1.0,
        c if c.is_uppercase() => 0.7,
        _ => 0.556,
    };
    text.chars().map(width).sum::<f64>() * if bold { 1.05 } else { 1.0 }
}

/// Text for an element or a quoted attribute.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// Sheets by their numbers: "Sheet 3", "Sheets 1, 2 and 5 to 8".
fn sheets(numbers: &[usize]) -> String {
    let mut runs: Vec<(usize, usize)> = vec![];
    for &n in numbers {
        match runs.last_mut() {
            Some(run) if run.1 + 1 == n => run.1 = n,
            _ => runs.push((n, n)),
        }
    }
    let mut words: Vec<String> = (runs.iter())
        .flat_map(|(from, to)| match to - from {
            0 => vec![from.to_string()],
            1 => vec![from.to_string(), to.to_string()],
            _ => vec![format!("{from} to {to}")],
        })
        .collect();
    let last = words.pop().unwrap_or_default();
    let list = if words.is_empty() {
        last
    } else {
        format!("{} and {last}", words.join(", "))
    };
    // The word and its number stay on one line.
    let s = if numbers.len() == 1 { "" } else { "s" };
    format!("Sheet{s}\u{a0}{list}")
}

/// Where the copies of a part are: "Sheet 1", or "Sheets 1 and 2: 4 each, Sheet 3: 1".
fn whereabouts(copies: &[(usize, u32)]) -> String {
    if let [(sheet, _)] = copies {
        return sheets(&[*sheet]);
    }
    let mut alike: Vec<(u32, Vec<usize>)> = vec![];
    for (sheet, n) in copies {
        match alike.iter_mut().find(|a| a.0 == *n) {
            Some(a) => a.1.push(*sheet),
            None => alike.push((*n, vec![*sheet])),
        }
    }
    let words: Vec<_> = (alike.iter())
        .map(|(n, on)| {
            let each = if on.len() > 1 { " each" } else { "" };
            format!("{}: {n}{each}", sheets(on))
        })
        .collect();
    words.join("<br>")
}

/// How a sheet's page is laid out.
#[derive(Clone, Copy)]
struct Page {
    /// Printed sideways, for a wide sheet.
    turned: bool,
    list: ListPlace,
    /// The box for the drawing.
    map: [f64; 2],
}

#[derive(Clone, Copy, PartialEq)]
enum ListPlace {
    Below,
    Beside,
    /// On pages of its own.
    After,
}

/// What fits on A4 and on Letter paper with 10 mm around it, upright.
const PAPER: [f64; 2] = [190.0, 256.0];
/// The head of a sheet's page, and the line under its drawing.
const HEAD: f64 = 17.0;
const FOOT: f64 = 6.0;
/// The list of parts beside a drawing, and the gap between them. In columns under a
/// drawing its parts have a little less room.
const COLUMN: [f64; 2] = [62.0, 4.0];
const UNDER: f64 = 58.0;

/// The height of the list of a sheet's parts in this many columns.
fn list_height(parts: &[PartCount], columns: usize) -> f64 {
    const LINE: f64 = 4.6;
    let rows: Vec<f64> = (parts.iter())
        .map(|p| {
            let column = if columns == 1 { COLUMN[0] } else { UNDER };
            let room = column - 7.0 - 4.0 - 14.0;
            let lines = (1.1 * 3.8 * text_width(&p.part.name, false) / room).ceil();
            lines.max(1.0) * LINE + 1.2
        })
        .collect();
    let tallest = rows.iter().copied().fold(0.0, f64::max);
    let mut height = tallest.max(rows.iter().sum::<f64>() / columns as f64);
    // Rows are not broken, so the columns can get higher than that.
    loop {
        let (mut used, mut filled) = (1, 0.0);
        for row in &rows {
            if filled + row > height + 1e-6 {
                (used, filled) = (used + 1, 0.0);
            }
            filled += row;
        }
        if used <= columns || height > 1e4 {
            return height + 8.0;
        }
        height += 1.0;
    }
}

/// The parts of a long list, as many as fit on each page of its own.
fn list_pages(mut parts: &[PartCount]) -> Vec<&[PartCount]> {
    let mut pages = vec![];
    while !parts.is_empty() {
        let fits = |n: &usize| list_height(&parts[..*n], 3) <= PAPER[1] - HEAD;
        // One that is too long for a page by itself goes on on the next.
        let on_it = (1..=parts.len()).take_while(fits).last().unwrap_or(1);
        let (page, rest) = parts.split_at(on_it);
        pages.push(page);
        parts = rest;
    }
    pages
}

/// How many of each part are on a sheet.
fn list(parts: &[PartCount]) -> String {
    let mut out = String::from("<ul class=\"on\">\n");
    for PartCount { part, copies } in parts {
        out += &format!(
            "<li><b>{}</b><span>{}</span><i>× {copies}</i></li>\n",
            part.number,
            escape(&part.name)
        );
    }
    out + "</ul>\n"
}

/// The layout that shows the sheet the largest. An upright page is easier to handle, and
/// a list on the same page to follow, so another has to be worth it.
fn page(sheet: &Sheet, parts: &[PartCount]) -> Page {
    let mut best: Option<(f64, Page)> = None;
    for turned in [false, true] {
        let [width, height] = if turned { [PAPER[1], PAPER[0]] } else { PAPER };
        let body = height - HEAD - FOOT;
        let columns = if turned { 4 } else { 3 };
        let below = body - list_height(parts, columns);
        let beside = width - COLUMN[0] - COLUMN[1];
        let ways = [
            (ListPlace::Below, [width, below], 1.0, below > 50.0),
            (
                ListPlace::Beside,
                [beside, body],
                0.97,
                list_height(parts, 1) <= body,
            ),
            (ListPlace::After, [width, body], 0.7, true),
        ];
        for (list, map, worth, possible) in ways {
            let worth = worth * sheet.fit(map).0 * if turned { 0.93 } else { 1.0 };
            if possible && best.is_none_or(|b| worth > b.0) {
                best = Some((worth, Page { turned, list, map }));
            }
        }
    }
    best.expect("a list can always go on its own page").1
}

fn rings(polygons: &[Polygon], scale: f64) -> Vec<Vec<Point>> {
    let ring = |r: &Vec<Point>| r.iter().map(|p| p.map(|v| v * scale)).collect();
    (polygons.iter())
        .flat_map(|p| std::iter::once(&p.outer).chain(&p.holes).map(ring))
        .collect()
}

impl Library {
    /// The papers that go beside the cut files of a layout: `job-sheet.html` and
    /// `parts.csv`.
    pub(super) fn papers(
        &self,
        request: &Request,
        layout: &Layout,
        checked: Checked,
        cut_files: &[ExportFile],
        options: PaperOptions,
    ) -> Result<[ExportFile; 2]> {
        let mut files = BTreeMap::<String, Vec<String>>::new();
        for file in cut_files {
            if let Some(id) = &file.sheet_id {
                files.entry(id.clone()).or_default().push(file.name.clone());
            }
        }
        let sheet = JobSheetOptions {
            unit: options.unit,
            files,
        };
        let paper = |name: &str, text| ExportFile {
            name: name.to_owned(),
            text,
            sheet_id: None,
        };
        Ok([
            paper(
                "job-sheet.html",
                self.job_page(request, layout, checked, &sheet)?,
            ),
            paper(
                "parts.csv",
                self.parts_csv(request, layout, options.decimal_comma)?,
            ),
        ])
    }

    /// A job sheet to print: what to fetch, a table of all parts with their numbers,
    /// and every sheet with the number on each piece. It is one HTML file without
    /// scripts or links, for A4 and Letter paper, and the same request and layout
    /// give the same bytes. The layout must satisfy the request.
    pub fn job_sheet(
        &self,
        request: &Request,
        layout: &Layout,
        options: &JobSheetOptions,
    ) -> Result<String> {
        let prepared = request.prepare_for(self, layout)?;
        let report = prepared.report(layout)?;
        self.job_page(request, layout, (&prepared, &report), options)
    }

    fn job_page(
        &self,
        request: &Request,
        layout: &Layout,
        (prepared, report): Checked,
        options: &JobSheetOptions,
    ) -> Result<String> {
        report.cuttable()?;
        let offcuts = offcut::for_report(prepared, report, layout, None, Default::default())?;
        let job = &prepared.job;
        let (unit, to_mm) = (options.unit, layout.units.to_mm());
        let names = self.names(request);
        let tally = self.parts_per_sheet(request, layout)?;
        let place: HashMap<&str, usize> = (names.iter().enumerate())
            .map(|(i, n)| (n.id.as_str(), i))
            .collect();
        let by_id: HashMap<&str, &LibraryPart> =
            self.parts.iter().map(|p| (p.id.as_str(), p)).collect();

        // The sheets, and their pages.
        let mut drawn: Vec<Sheet> = vec![];
        for sheet in &layout.sheets {
            let stock = (job.stocks.iter().find(|s| s.id == sheet.stock_id)).context("a stock")?;
            let size = [stock.width, stock.height].map(|v| v * to_mm);
            let named = |text: &str, rings: Vec<Vec<Point>>| {
                let [x0, y0, x1, y1] = crate::curves::bounds(&rings.concat());
                let text = format!("{text} {} {}", unit.size(x1 - x0, y1 - y0), unit.name());
                (rings, text)
            };
            let leftovers = offcuts.remnants.iter().filter(|r| r.sheet_id == sheet.id);
            drawn.push(Sheet {
                size,
                sides: size.map(|v| format!("{} {}", unit.number(v), unit.name())),
                outline: rings(&stock.outline, to_mm),
                defects: (stock.defects.iter())
                    .map(|d| named("Defect", rings(std::slice::from_ref(d), to_mm)))
                    .collect(),
                leftovers: leftovers
                    .map(|r| {
                        let [x, y] = r.origin_mm;
                        let mut rings = rings(&r.outline_mm, 1.0);
                        for p in rings.iter_mut().flatten() {
                            *p = [p[0] + x, p[1] + y];
                        }
                        named("Leftover", rings)
                    })
                    .collect(),
                used: size[1],
                pieces: (layout.placements.iter())
                    .filter(|p| p.sheet_id == sheet.id)
                    .map(|p| {
                        let a = Affine::placement(&p.transform).then(Affine::scale(to_mm));
                        (place[p.part_id.as_str()], a)
                    })
                    .collect(),
            });
            let last = drawn.last_mut().expect("a sheet");
            let defects = last
                .defects
                .iter()
                .flat_map(|(rings, _)| rings.iter().flatten());
            let corners = last.pieces.iter().flat_map(|(part, a)| {
                let [x0, y0, x1, y1] = by_id[names[*part].id.as_str()].bounds_mm;
                [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|p| a.apply(p))
            });
            let top = defects
                .copied()
                .chain(corners)
                .map(|p| p[1])
                .fold(0.0, f64::max);
            last.used = top.min(size[1]);
        }
        let pages: Vec<Page> = (drawn.iter().zip(&tally))
            .map(|(sheet, parts)| page(sheet, parts))
            .collect();

        // The parts, as finely as the largest drawing of each shows them.
        let picture_size = if names.len() > 12 {
            [22.0, 9.5]
        } else {
            [26.0, 15.0]
        };
        let mut finest = vec![0.0_f64; names.len()];
        for (sheet, page) in drawn.iter().zip(&pages) {
            let (scale, _) = sheet.fit(page.map);
            sheet
                .pieces
                .iter()
                .for_each(|(i, _)| finest[*i] = finest[*i].max(scale));
        }
        let shapes: Vec<Shape> = (names.iter().zip(finest))
            .map(|(name, finest)| {
                let part = by_id.get(name.id.as_str());
                let [w, h] = part.map_or([1.0; 2], |p| extent(p));
                let scale = finest.max((picture_size[0] / w).min(picture_size[1] / h));
                let polygons = part.map(|p| p.geometry()).unwrap_or_default();
                let rings = (polygons.iter().map(|p| &p.outer))
                    .chain(polygons.iter().flat_map(|p| &p.holes));
                Shape {
                    rings: rings.map(|r| coarse(r, 0.04 / scale)).collect(),
                    outlines: polygons.len(),
                    scale,
                    number: name.number,
                    name: name.name.clone(),
                    size: unit.size(w, h),
                }
            })
            .collect();

        let title = request
            .name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty());
        let pieces = layout.placements.len();
        let mut out = format!(
            "<!DOCTYPE html>\n<html lang=\"en-GB\">\n<head>\n<meta charset=\"utf-8\">\n\
             <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\n\
             <meta name=\"viewport\" content=\"width=1080\">\n<title>{}Job sheet</title>\n<style>\n{}</style>\n</head>\n<body>\n\
             <svg width=\"0\" height=\"0\" style=\"position:absolute\"><defs>\n\
             <pattern id=\"hatch\" width=\"2\" height=\"2\" patternUnits=\"userSpaceOnUse\" patternTransform=\"rotate(45)\"><path d=\"M0 0V2\" stroke=\"#000\" stroke-width=\".5\"/></pattern>\n",
            title
                .map(|t| format!("{}: ", escape(t)))
                .unwrap_or_default(),
            include_str!("job_sheet/style.css"),
        );
        for (i, shape) in shapes.iter().enumerate() {
            writeln!(
                out,
                "<path id=\"p{i}\" d=\"{}\"/>",
                path(&shape.rings, shape.scale)
            )?;
        }
        write!(
            out,
            "</defs></svg>\n<p class=\"hint\">To print this: Ctrl+P, or ⌘P on a Mac. It fits A4 and Letter paper.</p>\n\
             <section class=\"page\">\n<p class=\"kind\">Job sheet</p>\n<h1>{}</h1>\n<p class=\"sum\"><b>{}</b> on <b>{}</b></p>\n\
             <p class=\"fill\"><span>Material</span><span>Date</span><span>Cut by</span></p>\n",
            title.map_or("Nested parts".into(), escape),
            plural(pieces, "piece"),
            plural(layout.sheets.len(), "sheet"),
        )?;
        out += &self.to_fetch(request, job, layout, unit);
        let notes = self.before_cutting(request, job, layout, &names, &tally)?;
        if !notes.is_empty() {
            out += "<h2>Before you cut</h2>\n<ul class=\"note\">\n";
            for note in notes {
                writeln!(out, "<li>{}</li>", escape(note.trim()))?;
            }
            out += "</ul>\n";
        }
        let mut rows = String::new();
        for (i, (name, shape)) in names.iter().zip(&shapes).enumerate() {
            let on: Vec<(usize, u32)> = (tally.iter().enumerate())
                .filter_map(|(s, parts)| {
                    let part = parts.iter().find(|p| p.part.number == name.number)?;
                    Some((s + 1, part.copies))
                })
                .collect();
            if on.is_empty() {
                continue;
            }
            writeln!(
                rows,
                "<tr><td><i class=\"tick\"></i></td><td class=\"number\">{}</td><td>{}</td><td class=\"name\">{}</td>\
                 <td class=\"size\">{}</td><td class=\"count\">{}</td><td>{}</td></tr>",
                name.number,
                picture(i, by_id.get(name.id.as_str()).copied(), picture_size),
                escape(&name.name),
                shape.size,
                on.iter().map(|o| o.1).sum::<u32>(),
                whereabouts(&on)
            )?;
        }
        if !rows.is_empty() {
            write!(
                out,
                "<h2>Parts</h2>\n<table>\n<thead><tr><th>Done</th><th>No.</th><th></th><th>Name</th>\
                 <th>Size, {}</th><th>Pieces</th><th>Where</th></tr></thead>\n<tbody>\n{rows}</tbody>\n</table>\n",
                unit.name()
            )?;
        }
        out += "</section>\n";
        for (i, ((sheet, page), parts)) in drawn.iter().zip(&pages).zip(&tally).enumerate() {
            let id = &layout.sheets[i].id;
            let cut = request.cut_sheets.contains(id);
            let map = draw(sheet, &shapes, page.map);
            let head = format!(
                "<div class=\"top\"><h2>Sheet {} <small>of {}</small></h2>{}<div>{}<p><strong>{} {}</strong> · {}</p>{}</div></div>\n",
                i + 1,
                drawn.len(),
                if cut {
                    "<p class=\"done\">Already cut</p>"
                } else {
                    ""
                },
                title
                    .map(|t| format!("<p>{}</p>", escape(t)))
                    .unwrap_or_default(),
                unit.size(sheet.size[0], sheet.size[1]),
                unit.name(),
                plural(sheet.pieces.len(), "piece"),
                match options.files.get(id).filter(|f| !cut && !f.is_empty()) {
                    Some(files) => format!("<p>File: {}</p>", escape(&files.join(" or "))),
                    None => String::new(),
                }
            );
            let after = match page.list {
                ListPlace::After => list_pages(parts),
                _ => vec![],
            };
            let turned = if page.turned { " turned" } else { "" };
            write!(out, "<section class=\"page{turned}\"><div>\n{head}")?;
            let foot = foot(sheet, &map, &names, after.len());
            match page.list {
                ListPlace::Below => write!(out, "{}{foot}{}", map.svg, list(parts))?,
                ListPlace::Beside => write!(
                    out,
                    "<div class=\"with\"><div>{}{foot}</div>{}</div>",
                    map.svg,
                    list(parts)
                )?,
                ListPlace::After => write!(out, "{}{foot}", map.svg)?,
            }
            // Every page says which sheet it is about: they get apart in a workshop.
            for parts in after {
                write!(
                    out,
                    "</div></section>\n<section class=\"page\"><div>\n{head}{}",
                    list(parts)
                )?;
            }
            out += "</div></section>\n";
        }
        out += "</body>\n</html>\n";
        Ok(out)
    }

    /// What sheets to get, by their kind.
    fn to_fetch(&self, request: &Request, job: &Job, layout: &Layout, unit: LengthUnit) -> String {
        let to_mm = layout.units.to_mm();
        let mut rows = String::new();
        for (stock, asked) in job.stocks.iter().zip(&request.sheets) {
            let on: Vec<usize> = (layout.sheets.iter().enumerate())
                .filter(|(_, s)| s.stock_id == stock.id && !request.cut_sheets.contains(&s.id))
                .map(|(i, _)| i + 1)
                .collect();
            if on.is_empty() {
                continue;
            }
            let outline = (asked.from_import.as_ref())
                .and_then(|id| self.sheet_outlines.iter().find(|s| s.id == *id));
            // A plain rectangle can be drawn too.
            let area: f64 = stock.outline.iter().map(crate::curves::polygon_area).sum();
            let irregular = !stock.outline.is_empty() && area < 0.999 * stock.width * stock.height;
            let mut what = vec![];
            // The app's own ids are no names.
            let id = || (asked.id.as_deref()).filter(|id| !id.starts_with("sheet-type-"));
            let name = asked.name.as_deref().map(str::trim);
            let name = name.filter(|n| !n.is_empty()).or_else(id).unwrap_or("");
            if name.to_lowercase().contains("leftover ") {
                // It says so itself.
            } else if asked.use_first {
                what.push("leftover".to_owned());
            } else if irregular {
                what.push("irregular".to_owned());
            }
            if !name.is_empty() && !what.contains(&name.to_lowercase()) {
                what.push(name.to_owned());
            }
            if let Some(outline) = outline {
                what.push(format!(
                    "drawn in {}",
                    names::file_and_element(&outline.source).0
                ));
            }
            if !stock.defects.is_empty() {
                what.push(plural(stock.defects.len(), "defect"));
            }
            if asked.roll {
                what.push("cut off the roll".to_owned());
            }
            writeln!(
                rows,
                "<tr><td><i class=\"tick\"></i></td><td class=\"number\">{}</td><td class=\"name\">{} {}</td><td class=\"what\">{}</td><td>{}</td></tr>",
                on.len(),
                unit.size(stock.width * to_mm, stock.height * to_mm),
                unit.name(),
                escape(&what.join(", ")),
                sheets(&on),
            )
            .expect("string write");
        }
        if rows.is_empty() {
            return String::new();
        }
        format!(
            "<h2>Fetch</h2>\n<table>\n<thead><tr><th></th><th>Sheets</th><th>Size</th><th></th><th>For</th></tr></thead>\n<tbody>\n{rows}</tbody>\n</table>\n"
        )
    }

    /// What a person must know before cutting.
    fn before_cutting(
        &self,
        request: &Request,
        job: &Job,
        layout: &Layout,
        names: &[PartName],
        tally: &[Vec<PartCount>],
    ) -> Result<Vec<String>> {
        let mut notes = vec![guessed_sizes_note(&self.guessed_sizes(request))];
        let cut: Vec<usize> = (layout.sheets.iter().enumerate())
            .filter(|(_, s)| request.cut_sheets.contains(&s.id))
            .map(|(i, _)| i + 1)
            .collect();
        if !cut.is_empty() {
            let is = if cut.len() == 1 { "is" } else { "are" };
            notes.push(format!("{} {is} already cut.", sheets(&cut)));
        }
        let missing = not_placed(job, names, tally);
        if !missing.is_empty() {
            notes.push(format!(
                "Not on these sheets: {}.",
                some_parts(missing.into_iter())
            ));
        }
        let rest = self.unlisted(request, names);
        if !rest.is_empty() {
            notes.push(format!("In the drawings, but not in this job: {rest}."));
        }
        notes.push(near_own_edges(job, layout).unwrap_or_default());
        if let Some(engraving) = self.engraving(request, layout) {
            // The summary tells how to import again, which is too late on paper.
            let only_svg = engraving.svg_only_copies as usize;
            let in_dxf = EngravingReport {
                svg_only_copies: 0,
                ..engraving
            };
            notes.push(in_dxf.note());
            if only_svg > 0 {
                notes.push(format!(
                    "{} {} text, lines or images that only the SVG files have: the DXF files leave them out.",
                    plural(only_svg, "piece"),
                    if only_svg == 1 { "has" } else { "have" }
                ));
            }
        }
        let labels = self.label_report(request, layout)?;
        notes.push(labels_note(self, request, labels.as_ref()));
        notes.retain(|n| !n.is_empty());
        Ok(notes)
    }

    /// Parts of the library that the request does not name.
    fn unlisted(&self, request: &Request, names: &[PartName]) -> String {
        let listed: std::collections::HashSet<&str> = names.iter().map(|n| n.id.as_str()).collect();
        let mut all = request.clone();
        let wanted = self.wanted(request);
        if all.parts.is_empty() {
            all.parts = wanted;
        }
        let before = all.parts.len();
        let rest = self
            .parts
            .iter()
            .filter(|p| !listed.contains(p.id.as_str()) && self.same_as_sheet(p).is_none());
        let part = |p: &LibraryPart| {
            let once = ListedPart {
                id: p.id.clone(),
                quantity: 1,
                grain: None,
            };
            once.wanted(false)
        };
        all.parts.extend(rest.map(part));
        let names = self.names(&all).split_off(before);
        some_parts(names.iter().map(|n| names::brief(&n.name)))
    }
}

/// The parts that are on no sheet, and those with fewer copies than are wanted, with
/// how many are missing, for a sentence.
fn not_placed(job: &Job, names: &[PartName], tally: &[Vec<PartCount>]) -> Vec<String> {
    let mut placed = HashMap::<u32, u32>::new();
    for p in tally.iter().flatten() {
        *placed.entry(p.part.number).or_default() += p.copies;
    }
    let wanted: HashMap<&str, u32> = (job.parts.iter())
        .map(|p| (p.id.as_str(), p.quantity))
        .collect();
    let part = |n: &PartName| {
        let placed = placed.get(&n.number).copied().unwrap_or(0);
        let wanted = wanted.get(n.id.as_str()).copied().unwrap_or(0);
        // In the fill modes a quantity is only the most that there can be.
        let missing = match job.mode {
            Mode::All => wanted.saturating_sub(placed),
            _ => 0,
        };
        match missing {
            0 if placed > 0 => None,
            0 => Some(n.in_words()),
            _ => Some(format!("{} ({missing} of {wanted} pieces)", n.in_words())),
        }
    };
    names.iter().filter_map(part).collect()
}

fn extent(part: &LibraryPart) -> [f64; 2] {
    let [x0, y0, x1, y1] = part.bounds_mm;
    [x1 - x0, y1 - y0]
}

/// A small drawing of a part.
fn picture(index: usize, part: Option<&LibraryPart>, [width, height]: [f64; 2]) -> String {
    let Some(part) = part else {
        return String::new();
    };
    let [w, h] = extent(part);
    let s = ((width - 1.0) / w).min((height - 1.0) / h);
    let to = Affine {
        m: [[s, 0.0], [0.0, -s]],
        t: [
            width / 2.0 - s * (part.bounds_mm[0] + w / 2.0),
            height / 2.0 + s * (part.bounds_mm[1] + h / 2.0),
        ],
    };
    format!(
        "<svg class=\"piece\" width=\"{width}mm\" height=\"{height}mm\" viewBox=\"0 0 {width} {height}\"><use href=\"#p{index}\" transform=\"{}\" stroke-width=\"{}\"/></svg>",
        matrix(&to),
        crate::export::num(0.25 / s)
    )
}

/// The line under a sheet's drawing, whose list of parts is on so many pages after it.
fn foot(sheet: &Sheet, map: &Map, names: &[PartName], after: usize) -> String {
    let mut words = vec![];
    if !map.missed.is_empty() {
        let missed: Vec<_> = (map.missed.iter())
            .map(|(i, n)| format!("{n} × {}", names[*i].in_words()))
            .collect();
        words.push(format!(
            "<b>Too small for a number here: {}.</b>",
            escape(&missed.join(", "))
        ));
    }
    if !sheet.defects.is_empty() {
        words.push("Hatched: defects.".into());
    }
    if !sheet.leftovers.is_empty() {
        let drawn = if map.short { ", not drawn in full" } else { "" };
        words.push(format!("Dashed: what is left over{drawn}."));
    }
    match after {
        0 => {}
        1 => words.push("The parts on it are on the next page.".into()),
        n => words.push(format!("The parts on it are on the next {n} pages.")),
    }
    format!("<p class=\"small\">{}</p>\n", words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_as_high_as_its_longest_name() {
        let part = |name: &str| PartCount {
            part: PartName {
                id: "a".into(),
                number: 1,
                name: name.into(),
            },
            copies: 1,
        };
        let names = [part(&"x".repeat(300)), part("a"), part("b"), part("c")];
        // Its lines are about 40 mm long, and those of the others beside it.
        assert!(
            (80.0..120.0).contains(&list_height(&names, 3)),
            "{}",
            list_height(&names, 3)
        );
        assert!(list_height(&names[1..], 3) < 16.0);
        assert_eq!(list_pages(&names).len(), 1);
        // One that is longer than a page does not stop the others.
        let names = [part(&"x".repeat(3000)), part("a"), part("b")];
        let pages: Vec<usize> = list_pages(&names).iter().map(|p| p.len()).collect();
        assert_eq!(pages, [1, 2]);
    }

    #[test]
    fn copies_without_a_place_are_counted() {
        let names: Vec<PartName> = (["Side", "Shelf", "Back", "Foot"].iter().zip(1..))
            .map(|(name, number)| PartName {
                id: format!("kit-{number}"),
                number,
                name: (*name).to_owned(),
            })
            .collect();
        let on = |part: usize, copies| PartCount {
            part: names[part].clone(),
            copies,
        };
        let tally = [vec![on(0, 2), on(1, 1)], vec![on(1, 2)]];
        let said = |mode: Mode| {
            // The request leaves out the foot with a quantity of 0.
            let part = |(id, quantity): (&str, u32)| Part {
                id: id.to_owned(),
                quantity,
                geometry: vec![],
                rotations: Rotations::Free,
                allow_mirror: false,
                priority: 0.0,
            };
            let job = Job {
                version: 1,
                name: String::new(),
                units: Units::Mm,
                parts: [("kit-1", 2), ("kit-2", 4), ("kit-3", 2)].map(part).into(),
                stocks: vec![],
                clearance: 0.0,
                edge_clearance: 0.0,
                mode,
            };
            not_placed(&job, &names, &tally).join(", ")
        };
        assert_eq!(
            said(Mode::All),
            "2 Shelf (1 of 4 pieces), 3 Back (2 of 2 pieces), 4 Foot"
        );
        // Here a quantity is the most there may be, and not a wish.
        assert_eq!(said(Mode::FillArea), "3 Back, 4 Foot");
    }
}
