//! The sheets of an Excel or LibreOffice workbook as text, a line for each row with
//! tabs between its cells, for a parts list to be read from.
use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result, anyhow, bail, ensure};
use roxmltree::{Document, Node};

/// Most bytes that the files of a workbook may unpack to, and that a sheet's text may
/// take.
const MOST: usize = 64 << 20;
/// Rows and columns that a sheet can have in either program.
const LAST: [usize; 2] = [1_048_576, 16_384];

/// One sheet of a workbook. Hidden rows and columns are not in its text: a filter
/// leaves them out because they are not wanted.
#[derive(Debug, Default)]
pub(super) struct Sheet {
    pub name: String,
    pub text: String,
    /// Hidden rows, and hidden columns, that hold something.
    pub hidden: [usize; 2],
    /// Whether it was the one on screen when the workbook was saved.
    pub open: bool,
}

/// The visible sheets that hold something, in the workbook's order.
pub(super) fn sheets(bytes: &[u8]) -> Result<Vec<Sheet>> {
    let files = Archive::open(bytes).context("this file is damaged: it cannot be unpacked")?;
    let mut sheets = if files.has("_rels/.rels") {
        excel(&files)
    } else if files.has("content.xml") {
        open_document(&files)
    } else {
        bail!(
            "this is not a workbook that can be read here: save the list as an Excel workbook (.xlsx) or as CSV"
        )
    }
    .context("this workbook cannot be read; save the list as CSV")?;
    sheets.retain(|s| !s.text.is_empty());
    ensure!(!sheets.is_empty(), "this workbook has no filled cells");
    Ok(sheets)
}

/// The files of a ZIP archive, unpacked when they are asked for.
struct Archive<'a> {
    bytes: &'a [u8],
    /// Bytes that may still be unpacked.
    left: Cell<usize>,
    /// Name; how it is packed, its packed size and where it starts.
    files: HashMap<String, (usize, usize, usize)>,
}

/// A little-endian number of `N` bytes.
fn number_at<const N: usize>(bytes: &[u8], at: usize) -> Option<usize> {
    let digits = bytes.get(at..at.checked_add(N)?)?;
    Some(digits.iter().rev().fold(0, |n, &b| n << 8 | usize::from(b)))
}

impl<'a> Archive<'a> {
    fn open(bytes: &'a [u8]) -> Option<Self> {
        // The last record says where the list of files is. Only a comment of up to
        // 65,535 bytes may follow it.
        let end = (bytes.len().saturating_sub(22 + 65_535)..bytes.len())
            .rev()
            .find(|&at| bytes[at..].starts_with(b"PK\x05\x06"))?;
        let mut at = number_at::<4>(bytes, end + 16)?;
        let mut files = HashMap::new();
        for _ in 0..number_at::<2>(bytes, end + 10)? {
            if !bytes.get(at..)?.starts_with(b"PK\x01\x02") {
                return None;
            }
            let long = number_at::<2>(bytes, at + 28)?;
            let name = String::from_utf8_lossy(bytes.get(at + 46..at + 46 + long)?);
            let file = (
                number_at::<2>(bytes, at + 10)?,
                number_at::<4>(bytes, at + 20)?,
                number_at::<4>(bytes, at + 42)?,
            );
            files.insert(name.replace('\\', "/"), file);
            at += 46 + long + number_at::<2>(bytes, at + 30)? + number_at::<2>(bytes, at + 32)?;
        }
        let left = Cell::new(MOST);
        Some(Self { bytes, left, files })
    }

    fn has(&self, name: &str) -> bool {
        self.files.contains_key(name)
    }

    fn text(&self, name: &str) -> Result<String> {
        let packed = || {
            let &(how, long, at) = self.files.get(name)?;
            // Before the contents, the name again and fields that the list has not.
            let start = at
                + 30
                + number_at::<2>(self.bytes, at + 26)?
                + number_at::<2>(self.bytes, at + 28)?;
            Some((how, self.bytes.get(start..start.checked_add(long)?)?))
        };
        let bytes = match packed().with_context(|| format!("{name} is missing"))? {
            (0, bytes) => bytes.to_vec(),
            (8, bytes) => {
                miniz_oxide::inflate::decompress_to_vec_with_limit(bytes, self.left.get())
                    .map_err(|_| anyhow!("{name} is damaged or too large"))?
            }
            _ => bail!("{name} is packed in an unknown way"),
        };
        self.left.set(self.left.get().saturating_sub(bytes.len()));
        String::from_utf8(bytes).with_context(|| format!("{name} is not UTF-8"))
    }

    /// What a file of an Excel workbook points to; the package itself with "".
    fn links(&self, from: &str) -> Result<Vec<Link>> {
        let at = from.rfind('/').map_or(0, |at| at + 1);
        let (folder, name) = from.split_at(at);
        let text = self.text(&format!("{folder}_rels/{name}.rels"))?;
        let document = Document::parse(&text)?;
        let link = |link: Node| {
            let target = attribute(link, "Target")?;
            let path = target.strip_prefix('/').map(str::to_owned);
            Some(Link {
                id: attribute(link, "Id")?.to_owned(),
                kind: attribute(link, "Type")?.rsplit('/').next()?.to_owned(),
                path: path.unwrap_or_else(|| format!("{folder}{target}")),
            })
        };
        Ok(all(document.root(), "Relationship")
            .filter_map(link)
            .collect())
    }
}

struct Link {
    id: String,
    /// Such as `worksheet`.
    kind: String,
    path: String,
}

/// Elements of this name in any namespace: strict and older workbooks have their own.
fn all<'a, 'i>(node: Node<'a, 'i>, name: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    node.descendants()
        .filter(move |n| n.tag_name().name() == name)
}

fn attribute<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    (node.attributes()).find_map(|a| (a.name() == name).then(|| a.value()))
}

fn count(node: Node, name: &str) -> Option<usize> {
    attribute(node, name)?.trim().parse().ok()
}

fn is_on(node: Node, name: &str) -> bool {
    matches!(attribute(node, name), Some("1" | "true"))
}

/// The rows of a sheet: their number from 1, and their filled cells with their column
/// from 0.
#[derive(Default)]
struct Rows {
    rows: Vec<(usize, Vec<(usize, String)>)>,
    /// What their text takes, at the least.
    size: usize,
}

impl Rows {
    fn push(&mut self, at: usize, cells: Vec<(usize, String)>) -> Result<()> {
        let Some(last) = cells.last().map(|c| c.0) else {
            return Ok(());
        };
        let above = self.rows.last().map_or(0, |r| r.0);
        ensure!(
            (above + 1..=LAST[0]).contains(&at)
                && last < LAST[1]
                && cells.is_sorted_by(|a, b| a.0 < b.0),
            "its cells are out of order"
        );
        self.size += last + cells.iter().map(|c| c.1.len()).sum::<usize>();
        ensure!(self.size <= MOST, "it is too large");
        self.rows.push((at, cells));
        Ok(())
    }

    /// An empty row keeps its line, so that a message can name a row by its number.
    fn text(&self) -> String {
        // A single column may be a CSV file opened as it is, with all in one cell.
        let one = self
            .rows
            .iter()
            .all(|r| r.1.last().is_some_and(|c| c.0 == 0));
        let (mut text, mut line) = (String::new(), 1);
        for (at, cells) in &self.rows {
            text.extend(std::iter::repeat_n('\n', at - line));
            line = *at;
            let mut column = 0;
            for (to, cell) in cells {
                text.extend(std::iter::repeat_n('\t', to - column));
                column = *to;
                if !one && cell.contains(['"', ',', ';', '|']) {
                    text += &format!("\"{}\"", cell.replace('"', "\"\""));
                } else {
                    text += cell;
                }
            }
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text
    }
}

/// A cell's text on one line.
fn tidy(text: &str) -> String {
    // Excel's sign for a line break that XML cannot hold.
    let text = text.replace("_x000D_", " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A stored number without the last digits of its binary fraction: 560, not
/// 559.99999999999989.
fn rounded(value: &str) -> String {
    match value.trim().parse::<f64>() {
        Ok(v) if v.abs() < 1e6 => ((v * 1e9).round() / 1e9).to_string(),
        _ => value.trim().to_owned(),
    }
}

/// Day 1 is 1 January 1900. A size typed as 1/2 is often a date by now, and must not
/// be read as 46,024 mm.
fn date(day: f64) -> String {
    // Days to a date after Howard Hinnant's public description of the calendar.
    let days = day as i64 + 693_899;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let (day, month) = (
        of_year - (153 * month + 2) / 5 + 1,
        if month < 10 { month + 3 } else { month - 9 },
    );
    let year = year + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

fn excel(files: &Archive) -> Result<Vec<Sheet>> {
    let start = files.links("")?;
    let start = start.iter().find(|l| l.kind == "officeDocument");
    let start = &start.context("the workbook itself is missing")?.path;
    let book = files.text(start)?;
    let book = Document::parse(&book)?;
    let links = files.links(start)?;
    let of_kind = |kind: &str| {
        let link = links.iter().find(|l| l.kind == kind && files.has(&l.path));
        link.map(|l| files.text(&l.path)).transpose()
    };
    let strings = match of_kind("sharedStrings")? {
        None => vec![],
        Some(text) => all(Document::parse(&text)?.root(), "si")
            .map(written)
            .collect(),
    };
    let styles = match of_kind("styles")? {
        None => HashMap::new(),
        Some(text) => styles(&Document::parse(&text)?),
    };
    // Workbooks of old Macs count the days from 1904.
    let since =
        f64::from(1462 * i32::from(all(book.root(), "workbookPr").any(|p| is_on(p, "date1904"))));
    let open = all(book.root(), "workbookView")
        .find_map(|v| count(v, "activeTab"))
        .unwrap_or(0);
    let mut sheets = vec![];
    for (i, sheet) in all(book.root(), "sheet").enumerate() {
        // A chart has a sheet of its own, without cells.
        let link = (links.iter())
            .find(|l| attribute(sheet, "id") == Some(&l.id))
            .filter(|l| l.kind == "worksheet" && files.has(&l.path));
        let (Some(link), None | Some("visible")) = (link, attribute(sheet, "state")) else {
            continue;
        };
        let text = files.text(&link.path)?;
        let document = Document::parse(&text)?;
        let unseen: Vec<_> = all(document.root(), "col")
            .filter(|c| is_on(*c, "hidden"))
            .filter_map(|c| Some(count(c, "min")?..=count(c, "max")?))
            .collect();
        let mut lines = Rows::default();
        let (mut at, mut rows, mut columns) = (0, 0, HashSet::new());
        for row in all(document.root(), "row") {
            at = count(row, "r").unwrap_or(at + 1);
            let mut cells = vec![];
            let mut column = 0;
            for cell in row.children().filter(|c| c.tag_name().name() == "c") {
                column = attribute(cell, "r")
                    .and_then(column_of)
                    .unwrap_or(column + 1);
                let value = all(cell, "v").next().and_then(|v| v.text()).unwrap_or("");
                let text = match attribute(cell, "t") {
                    Some("inlineStr") => written(cell),
                    Some("str" | "e" | "d") => tidy(value),
                    // A program that does not calculate writes a formula alone.
                    _ if value.trim().is_empty() => (all(cell, "f").next())
                        .map(|f| format!("={}", tidy(f.text().unwrap_or(""))))
                        .unwrap_or_default(),
                    Some("s") => value
                        .trim()
                        .parse()
                        .ok()
                        .and_then(|i: usize| strings.get(i))
                        .cloned()
                        .unwrap_or_default(),
                    Some("b") => (if value.trim() == "1" { "yes" } else { "no" }).to_owned(),
                    _ => {
                        let day = value.trim().parse().unwrap_or(0.0);
                        match count(cell, "s").and_then(|s| styles.get(&s)) {
                            Some(Shown::Date) if (1.0..2_958_466.0).contains(&day) => {
                                date(day + since)
                            }
                            Some(Shown::Digits(many)) => format!("{:0>many$}", rounded(value)),
                            _ => rounded(value),
                        }
                    }
                };
                if text.is_empty() {
                    continue;
                }
                if unseen.iter().any(|c| c.contains(&column)) {
                    columns.insert(column);
                } else {
                    cells.push((column - 1, text));
                }
            }
            if is_on(row, "hidden") {
                rows += usize::from(!cells.is_empty());
            } else {
                lines.push(at, cells)?;
            }
        }
        sheets.push(Sheet {
            name: attribute(sheet, "name").unwrap_or("").to_owned(),
            text: lines.text(),
            hidden: [rows, columns.len()],
            open: i == open,
        });
    }
    Ok(sheets)
}

/// The text of a cell or a shared string: its runs, but not how to pronounce them.
fn written(node: Node) -> String {
    let runs = all(node, "t").filter(|t| !t.ancestors().any(|a| a.tag_name().name() == "rPh"));
    tidy(&runs.filter_map(|t| t.text()).collect::<String>())
}

/// Column 1 of `A7`, 28 of `AB7`.
fn column_of(cell: &str) -> Option<usize> {
    let letters = cell.chars().take_while(char::is_ascii_alphabetic);
    let column = letters.take(4).fold(0, |n, c| {
        n * 26 + (c.to_ascii_uppercase() as usize - 'A' as usize) + 1
    });
    (1..=LAST[1]).contains(&column).then_some(column)
}

/// How a style shows a number, where that is not the number itself.
enum Shown {
    Date,
    /// With zeros before it: part 0042.
    Digits(usize),
}

/// The cell styles with such a format, by their number.
fn styles(styles: &Document) -> HashMap<usize, Shown> {
    let own: HashMap<_, _> = all(styles.root(), "numFmt")
        .filter_map(|f| Some((count(f, "numFmtId")?, attribute(f, "formatCode")?)))
        .collect();
    let shown = |id: usize| match own.get(&id) {
        Some(code) if code.len() > 1 && code.bytes().all(|b| b == b'0') => {
            Some(Shown::Digits(code.len()))
        }
        // Letters in quotes or brackets, such as "day" or [Red], are not the format's own.
        Some(code) => {
            let mut until = None;
            let is_date = code.chars().any(|c| {
                if until.is_some() {
                    until = until.filter(|&end| end != c);
                    return false;
                }
                until = match c {
                    '"' => Some('"'),
                    '[' => Some(']'),
                    _ => None,
                };
                matches!(c, 'd' | 'D' | 'y' | 'Y')
            });
            is_date.then_some(Shown::Date)
        }
        None => matches!(id, 14..=22 | 27..=36 | 45..=47 | 50..=58).then_some(Shown::Date),
    };
    let cells = all(styles.root(), "cellXfs").next();
    (cells.into_iter().flat_map(|c| c.children()))
        .filter(|x| x.tag_name().name() == "xf")
        .enumerate()
        .filter_map(|(i, x)| Some((i, shown(count(x, "numFmtId")?)?)))
        .collect()
}

fn open_document(files: &Archive) -> Result<Vec<Sheet>> {
    let content = files.text("content.xml")?;
    let content = Document::parse(&content)?;
    let settings = if files.has("settings.xml") {
        files.text("settings.xml")?
    } else {
        "<none/>".into()
    };
    let settings = Document::parse(&settings)?;
    let open = all(settings.root(), "config-item")
        .find(|i| attribute(*i, "name") == Some("ActiveTable"))
        .and_then(|i| i.text());
    let unseen: HashSet<_> = all(content.root(), "style")
        .filter(|s| all(*s, "table-properties").any(|p| attribute(p, "display") == Some("false")))
        .filter_map(|s| attribute(s, "name"))
        .collect();
    let is_hidden =
        |node: Node| matches!(attribute(node, "visibility"), Some("collapse" | "filter"));
    let mut sheets = vec![];
    for table in all(content.root(), "table") {
        if attribute(table, "style-name").is_some_and(|s| unseen.contains(s)) {
            continue;
        }
        let mut hidden_columns = vec![];
        for column in all(table, "table-column") {
            let many = count(column, "number-columns-repeated")
                .unwrap_or(1)
                .min(LAST[1]);
            hidden_columns.extend(std::iter::repeat_n(is_hidden(column), many));
        }
        let mut lines = Rows::default();
        let (mut at, mut rows, mut columns) = (0, 0, HashSet::new());
        for row in all(table, "table-row") {
            let mut cells = vec![];
            let mut column = 0;
            for cell in row
                .children()
                .filter(|c| matches!(c.tag_name().name(), "table-cell" | "covered-table-cell"))
            {
                let many = count(cell, "number-columns-repeated").unwrap_or(1);
                let paragraphs = || {
                    cell.children()
                        .filter(|p| p.tag_name().name() == "p")
                        .flat_map(|p| {
                            p.descendants()
                                .filter_map(|t| match t.tag_name().name() {
                                    // Spaces and line breaks are elements of their own.
                                    "s" | "tab" | "line-break" => Some(" "),
                                    _ if t.is_text() => t.text(),
                                    _ => None,
                                })
                                .chain([" "])
                        })
                        .collect::<String>()
                };
                let text = match attribute(cell, "value-type") {
                    Some("float" | "percentage" | "currency") => {
                        rounded(attribute(cell, "value").unwrap_or(""))
                    }
                    Some("date") => attribute(cell, "date-value").unwrap_or("").to_owned(),
                    Some("boolean") => (if attribute(cell, "boolean-value") == Some("true") {
                        "yes"
                    } else {
                        "no"
                    })
                    .to_owned(),
                    Some(_) => tidy(&paragraphs()),
                    None => match attribute(cell, "formula")
                        .and_then(|f| f.find('=').map(|i| &f[i..]))
                    {
                        Some(formula) => tidy(formula),
                        None => tidy(&paragraphs()),
                    },
                };
                if !text.is_empty() {
                    ensure!(column + many <= LAST[1], "its cells are out of order");
                    for column in column..column + many {
                        if hidden_columns.get(column) == Some(&true) {
                            columns.insert(column);
                        } else {
                            cells.push((column, text.clone()));
                        }
                    }
                }
                column += many;
            }
            let many = count(row, "number-rows-repeated").unwrap_or(1);
            if !cells.is_empty() && is_hidden(row) {
                rows += many;
            } else if !cells.is_empty() {
                ensure!(at + many <= LAST[0], "its rows are out of order");
                for line in at + 1..=at + many {
                    lines.push(line, cells.clone())?;
                }
            }
            at += many;
        }
        let name = attribute(table, "name").unwrap_or("");
        sheets.push(Sheet {
            name: name.to_owned(),
            text: lines.text(),
            hidden: [rows, columns.len()],
            open: open == Some(name),
        });
    }
    Ok(sheets)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A ZIP archive of these files, every other one packed.
    pub fn zip(files: &[(&str, &str)]) -> Vec<u8> {
        let (mut bytes, mut list) = (vec![], vec![]);
        let two = |n: usize| (n as u16).to_le_bytes();
        let four = |n: usize| (n as u32).to_le_bytes();
        for (i, (name, text)) in files.iter().enumerate() {
            let packed = if i % 2 == 0 {
                miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 6)
            } else {
                text.as_bytes().to_vec()
            };
            let how = [two(20), two(0), two(8 * (1 - i % 2)), two(0), two(0)].concat();
            let sizes = [four(0), four(packed.len()), four(text.len())].concat();
            let start = bytes.len();
            bytes.extend([&b"PK\x03\x04"[..], &how, &sizes, &two(name.len()), &two(3)].concat());
            bytes.extend([name.as_bytes(), b"abc", &packed].concat());
            list.extend([&b"PK\x01\x02"[..], &two(20), &how, &sizes, &two(name.len())].concat());
            list.extend([&[0; 12][..], &four(start), name.as_bytes()].concat());
        }
        let start = bytes.len();
        bytes.extend(&list);
        let many = two(files.len());
        bytes.extend([&b"PK\x05\x06"[..], &[0; 4], &many, &many].concat());
        bytes.extend([&four(list.len())[..], &four(start), &two(4), b"note"].concat());
        bytes
    }

    /// An Excel workbook of these sheets: name, attributes, contents of the worksheet.
    pub fn excel(sheets: &[(&str, &str, &str)]) -> Vec<u8> {
        let mut listed = String::new();
        let mut links = String::new();
        let mut files = vec![];
        for (i, (name, attributes, rows)) in sheets.iter().enumerate() {
            let id = i + 7;
            listed +=
                &format!(r#"<x:sheet name="{name}" sheetId="{id}" {attributes} r:id="rId{i}"/>"#);
            links += &format!(
                r#"<Relationship Id="rId{i}" Type="http://x/worksheet" Target="worksheets/sheet{i}.xml"/>"#
            );
            files.push((
                format!("xl/worksheets/sheet{i}.xml"),
                format!(r#"<worksheet xmlns="main"><sheetData>{rows}</sheetData></worksheet>"#),
            ));
        }
        let book = format!(
            r#"<x:workbook xmlns:x="main" xmlns:r="relationships"><x:bookViews><x:workbookView activeTab="1"/></x:bookViews><x:sheets>{listed}</x:sheets></x:workbook>"#
        );
        let links = format!(
            r#"<Relationships>{links}<Relationship Id="a" Type="http://x/sharedStrings" Target="/xl/sharedStrings.xml"/><Relationship Id="b" Type="http://x/styles" Target="styles.xml"/></Relationships>"#
        );
        let strings = r#"<sst><si><t>Part</t></si>
            <si><r><t xml:space="preserve">Side </t></r><r><t>12" left</t></r><rPh sb="0" eb="1"><t>saido</t></rPh></si>
            <si><t>two&#10;lines_x000D_here</t></si></sst>"#;
        let styles = r#"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="0000"/><numFmt numFmtId="165" formatCode="0 &quot;day&quot;[Red]"/><numFmt numFmtId="166" formatCode="dd/mm/yyyy"/></numFmts>
            <cellStyleXfs><xf numFmtId="14"/></cellStyleXfs>
            <cellXfs><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="164"/><xf numFmtId="165"/><xf numFmtId="166"/></cellXfs></styleSheet>"#;
        let start = r#"<Relationships><Relationship Id="a" Type="http://x/extended-properties" Target="docProps/app.xml"/><Relationship Id="b" Type="http://x/officeDocument" Target="/xl/book.xml"/></Relationships>"#;
        files.extend([
            ("_rels/.rels".into(), start.into()),
            ("xl/book.xml".into(), book),
            ("xl/_rels/book.xml.rels".into(), links),
            ("xl/sharedStrings.xml".into(), strings.into()),
            ("xl/styles.xml".into(), styles.into()),
        ]);
        zip(&(files.iter().map(|(n, t)| (n.as_str(), t.as_str()))).collect::<Vec<_>>())
    }

    const ROWS: &str = r#"<cols><col min="4" max="5" hidden="1"/></cols>
        <row r="1"><c r="A1" t="s"><v>0</v></c><c r="C1" t="inlineStr"><is><t>Qty</t></is></c><c r="D1" t="inlineStr"><is><t>Price</t></is></c></row>
        <row r="3"><c r="A3" t="s"><v>1</v></c><c r="B3"><v>559.99999999999989</v></c><c r="C3" t="str"><f>1+1</f><v>2</v></c><c r="D3"><v>9</v></c></row>
        <row r="4" hidden="1"><c r="A4"><v>7</v></c></row>
        <row><c t="s"><v>2</v></c><c s="1"><v>46024</v></c><c t="b"><v>1</v></c></row>
        <row r="6"><c r="A6" s="2"><v>42</v></c><c r="B6" s="3"><v>46024</v></c><c r="C6" s="4"><v>46024.5</v></c><c r="AB6"><v>-1.5</v></c></row>
        <row r="7"><c r="A7"><f>A1&amp;"x"</f><v/></c><c r="B7" t="str"><f>B1</f><v></v></c><c r="C7" s="2"/></row>
        <row r="9" spans="1:3"/>"#;

    #[test]
    fn an_excel_sheet_becomes_lines_of_cells() {
        let hidden = r#"state="hidden""#;
        let bytes = excel(&[
            ("Order", "", ROWS),
            ("Notes", hidden, ROWS),
            ("Empty", "", ""),
        ]);
        let sheets = sheets(&bytes).unwrap();
        assert_eq!(sheets.len(), 1);
        let sheet = &sheets[0];
        assert_eq!(
            (sheet.name.as_str(), sheet.open, sheet.hidden),
            ("Order", false, [1, 1])
        );
        let far = "\t".repeat(25);
        assert_eq!(
            sheet.text,
            format!(
                "Part\t\tQty\n\n\"Side 12\"\" left\"\t560\t2\n\ntwo lines here\t2026-01-02\tyes\n0042\t46024\t2026-01-02{far}-1.5\n\"=A1&\"\"x\"\"\"\n"
            )
        );
    }

    #[test]
    fn an_open_document_sheet_becomes_lines_of_cells() {
        let cell = |text: &str| {
            format!(r#"<t:table-cell o:value-type="string"><x:p>{text}</x:p></t:table-cell>"#)
        };
        let content = format!(
            r#"<o:document-content xmlns:o="office" xmlns:t="table" xmlns:x="text" xmlns:s="style">
            <s:style s:name="ta2"><s:table-properties t:display="false"/></s:style>
            <t:table t:name="Old" t:style-name="ta2"><t:table-row>{0}</t:table-row></t:table>
            <t:table t:name="Order"><t:table-column t:number-columns-repeated="3"/><t:table-column t:visibility="collapse"/>
            <t:table-row>{0}<t:table-cell t:number-columns-repeated="2"/><t:table-cell o:value-type="float" o:value="9"/></t:table-row>
            <t:table-row t:number-rows-repeated="2"><t:table-cell t:number-columns-repeated="16384"/></t:table-row>
            <t:table-row t:number-rows-repeated="2">{1}<t:table-cell t:number-columns-repeated="2" o:value-type="float" o:value="12.5"><x:p>12,5</x:p></t:table-cell></t:table-row>
            <t:table-row t:visibility="filter">{1}</t:table-row>
            <t:table-row><t:table-cell t:formula="of:=1+1"/><t:table-cell t:formula="of:=A1" o:value-type="string"/></t:table-row>
            <t:table-row><t:table-cell o:value-type="date" o:date-value="2026-01-02"><x:p>1/2</x:p></t:table-cell></t:table-row>
            <t:table-row t:number-rows-repeated="1048570"><t:table-cell/></t:table-row></t:table></o:document-content>"#,
            cell("Part"),
            cell("Side<x:s/><x:span>left</x:span>")
        );
        let bytes = zip(&[("mimetype", "spreadsheet"), ("content.xml", &content)]);
        let sheets = sheets(&bytes).unwrap();
        assert_eq!(sheets.len(), 1);
        assert_eq!(
            (sheets[0].name.as_str(), sheets[0].hidden),
            ("Order", [1, 1])
        );
        assert_eq!(
            sheets[0].text,
            "Part\n\n\nSide left\t12.5\t12.5\nSide left\t12.5\t12.5\n\n=1+1\n2026-01-02\n"
        );
    }

    #[test]
    fn damaged_workbooks_are_refused_in_words() {
        let whole = excel(&[("Order", "", ROWS)]);
        for end in 0..whole.len() - 8 {
            assert!(sheets(&whole[..end]).is_err(), "{end}");
        }
        // A changed byte may go unnoticed, but must not stop the program.
        for at in 0..whole.len() {
            let mut bytes = whole.clone();
            bytes[at] ^= 0x81;
            let _ = sheets(&bytes);
        }
        let refused = |bytes: &[u8]| format!("{:#}", sheets(bytes).unwrap_err());
        let repeated = r#"<table xmlns="t"><table-row number-rows-repeated="1000000"><table-cell number-columns-repeated="16384"><p>x</p></table-cell></table-row></table>"#;
        for (bytes, words) in [
            (whole[..99].to_vec(), "cannot be unpacked"),
            (
                zip(&[("Index/Document.iwa", "")]),
                "not a workbook that can be read here",
            ),
            (excel(&[("Order", "", "")]), "no filled cells"),
            (
                zip(&[("_rels/.rels", "<Relationships")]),
                "save the list as CSV",
            ),
            (zip(&[("content.xml", repeated)]), "too large"),
        ] {
            assert!(refused(&bytes).contains(words), "{}", refused(&bytes));
        }
    }
}
