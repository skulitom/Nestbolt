//! Parts lists as shops keep them in a spreadsheet: a row for each part with its
//! name, how many to cut and perhaps a size. A row that names an imported part
//! sets how many of it to cut; a row with a size is a rectangle or a disc of its
//! own, without a drawing.
use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result, bail, ensure};
use encoding_rs::{UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};
use nestbolt_validator::job::{MAX_COPIES, Rotations};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
    Library, LibraryPart, RequestPart, default_rotations, drawing_names::own_name, workbook,
};
use crate::export::num;
use crate::import::{Options as ImportOptions, import_svg};

const INCH: f64 = 25.4;
/// Most rows a list may have: a job takes as many part types.
const MAX_ROWS: usize = 2000;
/// Sizes a rectangle or a disc may have, in mm.
const SIDES: std::ops::RangeInclusive<f64> = 0.1..=100_000.0;

/// How a parts list is read.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ListOptions {
    /// Millimetres per unit of the sizes that state none, in their cell or in
    /// their column's title: 1, or 25.4 for inches.
    pub unit_mm: f64,
    /// Take only the rows of this material, by some of its words, from a list with
    /// several: parts of different boards cannot share a sheet.
    pub material: Option<String>,
    /// How many times to make everything on the list.
    pub sets: u32,
}

impl Default for ListOptions {
    fn default() -> Self {
        Self {
            unit_mm: 1.0,
            material: None,
            sets: 1,
        }
    }
}

/// Which side of a part its grain runs along.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Grain {
    /// Along its length: across, as a rectangle of a list is made.
    Length,
    /// Along its width: up.
    Width,
}

/// A part as a list asks for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListedPart {
    /// A library part id.
    pub id: String,
    pub quantity: u32,
    /// Absent when it may turn any way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grain: Option<Grain>,
}

impl ListedPart {
    /// For a request. The grain of a sheet runs along its longer side, which is
    /// `upright` for a sheet entered as 1220 × 2440.
    pub fn wanted(&self, upright: bool) -> RequestPart {
        RequestPart {
            id: self.id.clone(),
            name: None,
            quantity: self.quantity,
            rotations: match self.grain {
                None => default_rotations(),
                Some(grain) if (grain == Grain::Width) == upright => Rotations::List {
                    degrees: vec![0.0, 180.0],
                },
                Some(_) => Rotations::List {
                    degrees: vec![90.0, 270.0],
                },
            },
            allow_mirror: false,
            priority: 1.0,
        }
    }
}

/// A row that could not be used.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ListProblem {
    /// The line of the text it starts on, from 1.
    pub line: usize,
    /// Its cells.
    pub row: String,
    pub reason: String,
}

/// The rows of one material and thickness.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct ListBoard {
    /// Such as `18 mm birch`; empty for rows that name no material.
    pub label: String,
    pub parts: Vec<ListedPart>,
}

/// What a parts list asks for.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct ListReport {
    /// How the columns were read, such as `name, length (mm), width (mm), quantity`.
    pub columns: String,
    /// The parts to nest and how many of each.
    pub parts: Vec<ListedPart>,
    /// The materials, when there are parts of more than one. Each needs sheets of its
    /// own.
    pub boards: Vec<ListBoard>,
    /// Ids of the rectangles and discs added to the library.
    pub added: Vec<String>,
    /// Rows that could not be used: their parts would be missing.
    pub problems: Vec<ListProblem>,
    /// Imported parts among `parts` that no row names: a list of sizes alone does not
    /// speak of the drawings beside it.
    pub beside: Vec<String>,
    /// Imported parts that no row names, and that are not nested.
    pub unlisted: Vec<String>,
    /// What else to know, such as columns that were not used.
    pub notes: Vec<String>,
}

/// Whether a file is a parts list, by its ending. Some of these cannot be read, which
/// [`decode_list`] says.
pub fn is_list(file: &str) -> bool {
    const ENDINGS: [&str; 9] = [
        "csv", "tsv", "txt", "xlsx", "xlsm", "xlsb", "xls", "ods", "numbers",
    ];
    let ending = file.rsplit_once('.').map_or("", |(_, ending)| ending);
    ENDINGS.iter().any(|e| ending.eq_ignore_ascii_case(e))
}

/// The rows of a parts list's file as text.
#[derive(Clone, Debug, Default, Serialize)]
pub struct ListText {
    pub text: String,
    /// Of a workbook: the sheet that was read.
    pub sheet: Option<String>,
    /// Of a workbook: the names of all its sheets that hold something.
    pub sheets: Vec<String>,
    /// What to know about how the text was taken out of the file.
    pub notes: Vec<String>,
}

impl From<String> for ListText {
    fn from(text: String) -> Self {
        Self {
            text,
            ..Default::default()
        }
    }
}

/// A list's text from its file: a sheet of an Excel or LibreOffice workbook, or text
/// in UTF-8, in what Excel writes as Unicode text, or in the code page of Western
/// Europe. Without the name of a sheet it takes the one that looks most like a list.
pub fn decode_list(bytes: &[u8], sheet: Option<&str>) -> Result<ListText> {
    ensure!(
        !bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]),
        "this is an old Excel workbook or one with a password: save it as .xlsx without a password, or save the list as CSV"
    );
    if bytes.starts_with(b"PK\x03\x04") {
        return from_workbook(bytes, sheet);
    }
    for (bom, encoding) in [(&[0xFF, 0xFE][..], UTF_16LE), (&[0xFE, 0xFF], UTF_16BE)] {
        if bytes.starts_with(bom) {
            return Ok(encoding.decode(bytes).0.into_owned().into());
        }
    }
    let (text, _, bad) = UTF_8.decode(bytes);
    let text = if bad {
        WINDOWS_1252.decode(bytes).0
    } else {
        text
    };
    Ok(text.into_owned().into())
}

fn from_workbook(bytes: &[u8], wanted: Option<&str>) -> Result<ListText> {
    let mut sheets = workbook::sheets(bytes)?;
    let names: Vec<_> = sheets.iter().map(|s| s.name.clone()).collect();
    let titles = |text: &str| {
        let known = |cells: &[String]| cells.iter().filter(|c| title(c).is_some()).count();
        let rows = table(text).1;
        rows.iter().take(20).map(|r| known(&r.1)).max().unwrap_or(0)
    };
    let known: Vec<_> = sheets.iter().map(|s| titles(&s.text)).collect();
    let at = match wanted {
        Some(name) => {
            let same = |s: &workbook::Sheet| s.name.to_lowercase() == name.trim().to_lowercase();
            (sheets.iter().position(same)).with_context(|| {
                format!(
                    "the workbook has no sheet {name:?}; it has {}",
                    some(&names)
                )
            })?
        }
        // The most titles, then the sheet on screen, then the first.
        None => (0..sheets.len())
            .rev()
            .max_by_key(|&i| (known[i], sheets[i].open))
            .expect("a workbook has a sheet"),
    };
    let read = sheets.swap_remove(at);
    let mut notes = vec![];
    if names.len() > 1 {
        let alike: Vec<_> = (names.iter().zip(&known).enumerate())
            .filter(|&(i, (_, &k))| i != at && k > 1 && k == known[at])
            .map(|(_, (name, _))| name.clone())
            .collect();
        notes.push(format!(
            "read from the sheet {:?}; not read: {}",
            read.name,
            some(
                &names
                    .iter()
                    .filter(|n| **n != read.name)
                    .cloned()
                    .collect::<Vec<_>>()
            )
        ));
        if !alike.is_empty() {
            let (look, each) = if alike.len() == 1 {
                ("looks like a parts list too", "nest it")
            } else {
                ("look like parts lists too", "nest each")
            };
            notes.push(format!(
                "{} {look}: {each} as a job of its own",
                some(&alike)
            ));
        }
    }
    for (many, one, several) in [
        (read.hidden[0], "row", "rows"),
        (read.hidden[1], "column", "columns"),
    ] {
        if many > 0 {
            notes.push(format!(
                "{many} hidden {} left out",
                if many == 1 {
                    format!("{one} was")
                } else {
                    format!("{several} were")
                }
            ));
        }
    }
    Ok(ListText {
        text: read.text,
        sheet: Some(read.name),
        sheets: names,
        notes,
    })
}

/// The quantity in a file's name, such as `bracket_x4.dxf`, `4x bracket.svg` or
/// `bracket 4pcs.dxf`; none for `frame 2x4.dxf` and `bracket (4).dxf`, where the
/// number is a size or a second download.
pub fn quantity_in_name(file: &str) -> Option<u32> {
    // "2x plates/part.dxf" says nothing about part.dxf.
    let file = own_name(file);
    let stem = file
        .rsplit_once('.')
        .map_or(file, |(stem, _)| stem)
        .to_lowercase();
    let words: Vec<_> = (stem.split([' ', '_', '-', '[', ']', ',', '.', '+', '=']))
        .map(|w| w.trim_matches(['(', ')']))
        .filter(|w| !w.is_empty())
        .collect();
    const UNITS: [&str; 9] = [
        "pcs", "pc", "stk", "stück", "off", "pieces", "copies", "ea", "qty",
    ];
    let number = |w: &str| {
        w.parse::<u32>()
            .ok()
            .filter(|n| (1..=MAX_COPIES).contains(n))
    };
    let mut found = None;
    for (i, word) in words.iter().enumerate() {
        let before = i.checked_sub(1).map(|i| words[i]);
        let after = words.get(i + 1).copied();
        let marked = (UNITS
            .iter()
            .find_map(|u| word.strip_suffix(u).or(word.strip_prefix(u))))
        .and_then(number)
        // Not the second side of 2 x4.
        .or((word.strip_prefix(['x', '×']))
            .and_then(number)
            .filter(|_| before.and_then(number).is_none()))
        .or((word.strip_suffix(['x', '×']))
            .and_then(number)
            .filter(|_| after.and_then(number).is_none()));
        let spaced = number(word).filter(|_| {
            before == Some("qty") || after.is_some_and(|a| UNITS.contains(&a) && a != "qty")
        });
        if let Some(n) = marked.or(spaced) {
            if found.is_some_and(|f| f != n) {
                return None;
            }
            found = Some(n);
        }
    }
    found
}

/// The cells of a list, with the line that each row starts on. One separator
/// holds for the whole text; a cell in quotes may contain it, and line breaks.
fn table(text: &str) -> (Option<char>, Vec<(usize, Vec<String>)>) {
    let mut text = text.trim_start_matches('\u{feff}');
    let mut first = 1;
    // Excel's own first line, which names the separator.
    let mut separator = None;
    let head = text.lines().next().unwrap_or("").trim();
    if let Some(c) = head.strip_prefix("sep=").and_then(|s| s.chars().next()) {
        separator = Some(c);
        text = text.split_once('\n').map_or("", |(_, rest)| rest);
        first = 2;
    }
    let lines: Vec<_> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let separator = separator.or_else(|| {
        // Names may hold a comma, so it comes last.
        const SIGNS: [char; 4] = ['\t', ';', '|', ','];
        let with = SIGNS.map(|c| lines.iter().filter(|l| outside_quotes(l, c)).count());
        // Nobody types a tab: a few mark a sheet's cells, below any number of headings.
        if with[0] > 0 && with[0] == with.into_iter().max().unwrap_or(0) {
            return Some('\t');
        }
        (SIGNS.into_iter().zip(with))
            .find(|&(_, n)| 2 * n >= lines.len().max(1))
            .map(|(c, _)| c)
    });
    let mut rows = vec![];
    let (mut row, mut cell, mut quoted, mut line, mut start) =
        (vec![], String::new(), false, first, first);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            // A quote inside a cell is an inch mark.
            '"' if separator.is_some() && cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push((start, std::mem::take(&mut row)));
                line += 1;
                start = line;
            }
            '\r' if !quoted => {}
            c if !quoted && Some(c) == separator => row.push(std::mem::take(&mut cell)),
            c => {
                line += usize::from(c == '\n');
                cell.push(if c == '\n' { ' ' } else { c });
            }
        }
    }
    row.push(cell);
    rows.push((start, row));
    for (_, row) in &mut rows {
        for cell in row.iter_mut() {
            *cell = cell.split_whitespace().collect::<Vec<_>>().join(" ");
        }
    }
    rows.retain(|(_, row)| row.iter().any(|c| !c.is_empty()));
    (separator, rows)
}

fn outside_quotes(line: &str, separator: char) -> bool {
    let mut quoted = false;
    line.chars().any(|c| {
        quoted ^= c == '"';
        !quoted && c == separator
    })
}

/// Whether the list writes 12,5 for 12.5: some number must leave no other
/// reading. A lone 1,220 is taken as 1220.
fn decimal_comma(rows: &[(usize, Vec<String>)]) -> bool {
    let (mut comma, mut point) = (false, false);
    for cell in rows.iter().flat_map(|r| &r.1) {
        for run in cell.split(|c: char| !(c.is_ascii_digit() || c == ',' || c == '.')) {
            let run = run.trim_matches([',', '.']);
            let groups: Vec<_> = run.split([',', '.']).collect();
            let last = run.rfind([',', '.']).map(|i| run.as_bytes()[i]);
            let mixed = run.contains(',') && run.contains('.');
            let decimals = groups.len() == 2
                && (groups[1].len() != 3 || groups[0] == "0" || groups[0].len() > 3);
            match last {
                Some(b',') if mixed || decimals => comma = true,
                Some(b'.') if mixed || decimals => point = true,
                // Several of one kind part thousands.
                Some(b'.') if groups.len() > 2 => comma = true,
                _ => {}
            }
        }
    }
    comma && !point
}

/// A number as spreadsheets and people write it: 12.5, 12,5, 1,220 or 23 1/2.
fn number(text: &str, comma: bool) -> Option<f64> {
    let mut text = text.trim().replace(['\u{a0}', '\u{202f}', '\u{2009}'], " ");
    for (sign, fraction) in [
        ("½", "1/2"),
        ("¼", "1/4"),
        ("¾", "3/4"),
        ("⅛", "1/8"),
        ("⅜", "3/8"),
        ("⅝", "5/8"),
        ("⅞", "7/8"),
    ] {
        text = text.replace(sign, &format!(" {fraction}"));
    }
    if let Some((top, bottom)) = text.split_once('/') {
        let (whole, top) = match top.trim().rsplit_once([' ', '-']) {
            Some((whole, top)) => (whole.trim().parse::<u32>().ok()?, top),
            None => (0, top),
        };
        let (top, bottom): (u32, u32) = (top.trim().parse().ok()?, bottom.trim().parse().ok()?);
        return (bottom > 0 && top < bottom)
            .then(|| f64::from(whole) + f64::from(top) / f64::from(bottom));
    }
    // 1 220,5
    let (whole, decimals) = text
        .trim()
        .split_at(text.trim().find([',', '.']).unwrap_or(text.trim().len()));
    if whole.split(' ').skip(1).any(|group| group.len() != 3) {
        return None;
    }
    let text = whole.replace(' ', "") + decimals;
    if text.is_empty()
        || !text
            .chars()
            .all(|c| c.is_ascii_digit() || c == ',' || c == '.')
    {
        return None;
    }
    let groups: Vec<_> = text.split([',', '.']).collect();
    let last = text
        .rfind([',', '.'])
        .map(|i| char::from(text.as_bytes()[i]));
    let thousands = |groups: &[&str]| {
        (groups.first().is_some_and(|g| (1..=3).contains(&g.len()))
            && groups[1..].iter().all(|g| g.len() == 3))
        .then(|| groups.concat())
    };
    let plain = match last {
        None => text.clone(),
        Some(sign) => {
            let other = if sign == ',' { '.' } else { ',' };
            let parts_thousands = if text.contains(other) {
                false
            } else {
                groups.len() > 2
                    || (groups[1].len() == 3
                        && groups[0] != "0"
                        && groups[0].len() <= 3
                        && (sign == ',') != comma)
            };
            if parts_thousands {
                thousands(&groups)?
            } else {
                let (whole, decimals) = groups.split_at(groups.len() - 1);
                let whole = if whole.len() > 1 {
                    thousands(whole)?
                } else {
                    whole[0].to_owned()
                };
                format!("{whole}.{}", decimals[0])
            }
        }
    };
    plain.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// A length and the millimetres per unit that it states: `12.5`, `600 mm`, `23 1/2"`.
fn length(text: &str, comma: bool) -> Option<(f64, Option<f64>)> {
    const UNITS: [(&str, f64); 10] = [
        ("mm", 1.0),
        ("cm", 10.0),
        ("inches", INCH),
        ("inch", INCH),
        ("in", INCH),
        ("''", INCH),
        ("\"", INCH),
        ("”", INCH),
        ("″", INCH),
        ("m", 1000.0),
    ];
    let lower = text.trim().trim_end_matches('.').to_lowercase();
    let stated = UNITS
        .iter()
        .find_map(|(name, mm)| Some((lower.strip_suffix(name)?, *mm)));
    match stated {
        Some((text, mm)) => Some((number(text, comma)?, Some(mm))),
        None => Some((number(&lower, comma)?, None)),
    }
}

/// How many: `4`, `4.0`, `x4`, `4x`, `4 pcs`.
fn count(text: &str, comma: bool) -> Option<u32> {
    let lower = text.trim().to_lowercase();
    let mut bare = lower.trim_end_matches('.');
    for word in [
        "pieces", "pcs", "pc", "off", "ea", "stück", "stk", "st", "szt", "x", "×",
    ] {
        if let Some(rest) = bare.strip_suffix(word) {
            bare = rest;
            break;
        }
    }
    let bare = bare.trim().trim_start_matches(['x', '×']);
    let value = number(bare, comma)?;
    (value.fract() == 0.0 && value <= f64::from(MAX_COPIES)).then_some(value as u32)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    Rectangle([f64; 2]),
    Disc(f64),
}

/// The number of `Ø50`, `dia. 50` or `50 diameter`.
fn round(lower: &str) -> Option<&str> {
    (["ø", "⌀", "diameter ", "dia. ", "dia "]
        .iter()
        .find_map(|p| lower.strip_prefix(p)))
    .or(["ø", "⌀", " diameter", " dia.", " dia"]
        .iter()
        .find_map(|p| lower.strip_suffix(p)))
}

/// `600x300`, `600 × 300 mm`, `24x12in`, `Ø50`: the shape in mm, and a third
/// number, which is the thickness.
fn size(text: &str, comma: bool, unit_mm: f64) -> Option<(Shape, Option<f64>)> {
    let lower = text.trim().to_lowercase();
    if let Some(diameter) = round(&lower) {
        let (value, unit) = length(diameter, comma)?;
        return Some((Shape::Disc(value * unit.unwrap_or(unit_mm)), None));
    }
    let sides: Vec<_> = lower
        .replace(['×', '*'], "x")
        .replace(" by ", "x")
        .split('x')
        .map(|s| length(s, comma))
        .collect::<Option<_>>()?;
    // One unit at the end is meant for all: 24x12in.
    let shared = sides.last()?.1;
    let mm = |i: usize| {
        sides
            .get(i)
            .map(|&(v, unit): &(f64, Option<f64>)| v * unit.or(shared).unwrap_or(unit_mm))
    };
    match sides.len() {
        2 | 3 => Some((Shape::Rectangle([mm(0)?, mm(1)?]), mm(2))),
        _ => None,
    }
}

/// What a column holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Name,
    /// A running number: a name only where there is no other.
    Running,
    Quantity,
    Length,
    Width,
    Height,
    Diameter,
    Size,
    Thickness,
    Material,
    Grain,
    /// Whether the row counts at all.
    Enabled,
}

/// The titles of each kind of column, in the languages spreadsheets come in, the
/// surest first. One of several words also finds its column in "Part qty".
#[rustfmt::skip]
const TITLES: [(Field, &str); 12] = [
    (Field::Quantity, "qty|quantity|total qty|total quantity|qty total|count|copies|pcs|pieces|no off|off|number of parts|number of pieces|how many|amount\
        |anzahl|menge|stück|stückzahl|stk|quantité|qté|qte|nombre|cantidad|cant|unidades|quantità|q tà|qta|quantidade|qtd|aantal|stuks|ilość|szt|antal"),
    (Field::Diameter, "diameter|dia|ø|⌀|durchmesser|diamètre|diámetro|diametro"),
    (Field::Thickness, "thickness|thk|thick|t|gauge|dicke|stärke|staerke|épaisseur|epaisseur|espesor|grosor|spessore|espessura|dikte|grubość|tjocklek"),
    (Field::Length, "length|len|l|x|länge|laenge|longueur|longitud|largo|lunghezza|comprimento|lengte|długość|längd|længde"),
    (Field::Width, "width|w|y|wide|breite|b|largeur|ancho|larghezza|largura|breedte|szerokość|bredd|bredde"),
    (Field::Height, "height|h|high|depth|d|höhe|hoehe|tiefe|hauteur|profondeur|alto|altura|altezza|profondità|hoogte|diepte|wysokość"),
    (Field::Size, "size|dimensions|dimension|dims|wxh|w x h|lxw|l x w|lxwxt|l x w x t|lxwxh|l x w x h|format|maße|abmessung|abmessungen|taille|medidas|dimensiones|dimensioni|misure|medida|afmeting|afmetingen|wymiary"),
    (Field::Material, "material|mat|board|stock|sheet material|material name|werkstoff|platte|matière|matériau|materiale|materiaal|materiał"),
    (Field::Grain, "grain|grain direction|grain dir|maserung|faserrichtung|fil|veta|venatura|nerf"),
    (Field::Enabled, "enabled|active|include|included|aktiv"),
    (Field::Name, "name|part name|part|label|description|designation|title|part number|part no|part id|id|component|drawing|file|file name|filename\
        |teil|bezeichnung|benennung|zeichnung|teilenummer|datei|dateiname|nom|désignation|pièce|référence|nombre de pieza|pieza|descripción|referencia|nome|pezzo|descrizione|peça|naam|onderdeel|omschrijving|nazwa"),
    (Field::Running, "item|item no|item number|no|nr|pos|position|row|line|index|rep|repère|lp"),
];
/// Columns about something else, whatever other words they have.
const OTHER: [&str; 17] = [
    "edge",
    "band",
    "banding",
    "kante",
    "kanten",
    "cost",
    "price",
    "preis",
    "prix",
    "weight",
    "gewicht",
    "hole",
    "holes",
    "area",
    "tolerance",
    "scale",
    "speed",
];

/// A column by its title: what it holds, how sure that is (0 is best) and the
/// millimetres per unit that the title states.
fn title(cell: &str) -> Option<(Field, usize, Option<f64>)> {
    let lower = cell.trim().to_lowercase();
    if matches!(lower.as_str(), "#" | "№") {
        return Some((Field::Running, 0, None));
    }
    let mut words: Vec<_> = lower
        .split(|c: char| !(c.is_alphanumeric() || "\"″⌀".contains(c)))
        .filter(|w| !w.is_empty())
        .collect();
    let unit = words
        .last()
        .filter(|_| words.len() > 1)
        .and_then(|w| match *w {
            "mm" | "millimetres" | "millimeters" => Some(1.0),
            "cm" => Some(10.0),
            "m" => Some(1000.0),
            "in" | "inch" | "inches" | "\"" | "″" => Some(INCH),
            _ => None,
        });
    if unit.is_some() {
        words.pop();
        // "Length in mm"
        words.pop_if(|w| *w == "in");
    }
    let phrase = words.join(" ");
    let exact = TITLES.iter().find_map(|(field, titles)| {
        Some((
            *field,
            titles.split('|').position(|t| t.trim() == phrase)?,
            unit,
        ))
    });
    if exact.is_some() || words.iter().any(|w| OTHER.contains(w)) {
        return exact;
    }
    TITLES.iter().find_map(|(field, titles)| {
        let known = |w: &&str| w.chars().count() > 2 && titles.split('|').any(|t| t.trim() == *w);
        words.iter().any(known).then_some((*field, 100, unit))
    })
}

/// Which column holds what.
#[derive(Default)]
struct Columns {
    /// Best first; a running number only where there is no other.
    names: Vec<usize>,
    quantity: Option<usize>,
    /// Across, up; or the diameter; or both in one cell. With the unit of the title.
    across: Option<(usize, Option<f64>)>,
    up: Option<(usize, Option<f64>)>,
    diameter: Option<(usize, Option<f64>)>,
    size: Option<(usize, Option<f64>)>,
    thickness: Option<(usize, Option<f64>)>,
    material: Option<usize>,
    grain: Option<usize>,
    enabled: Option<usize>,
    unused: Vec<String>,
}

impl Columns {
    fn titled(cells: &[String]) -> Self {
        let titles: Vec<_> = cells.iter().map(|c| title(c)).collect();
        let all = |field: Field| {
            let mut found: Vec<_> = (titles.iter().enumerate())
                .filter_map(|(i, t)| t.filter(|t| t.0 == field).map(|t| (t.1, i, t.2)))
                .collect();
            found.sort_by_key(|f| (f.0, f.1));
            found
        };
        let first = |field: Field| all(field).first().map(|&(_, i, unit)| (i, unit));
        let mut names: Vec<_> = all(Field::Name).iter().map(|f| f.1).collect();
        if names.is_empty() {
            names = all(Field::Running).iter().map(|f| f.1).collect();
        }
        let (long, wide, high) = (
            first(Field::Length),
            first(Field::Width),
            first(Field::Height),
        );
        // Length runs along the grain and lies across, as cut lists have it. A
        // height beside both is the thickness.
        let (across, up, thick) = match (long, wide, high) {
            (Some(l), Some(w), high) => (Some(l), Some(w), high),
            (l, w, h) => (l.or(w), h, None),
        };
        let mut columns = Self {
            names,
            quantity: first(Field::Quantity).map(|f| f.0),
            across,
            up,
            diameter: first(Field::Diameter),
            size: first(Field::Size),
            thickness: first(Field::Thickness).or(thick),
            material: first(Field::Material).map(|f| f.0),
            grain: first(Field::Grain).map(|f| f.0),
            enabled: first(Field::Enabled).map(|f| f.0),
            unused: vec![],
        };
        columns.unused = (cells.iter().enumerate())
            .filter(|(i, c)| {
                !c.is_empty()
                    && !columns.uses(*i)
                    && !matches!(titles[*i], Some((Field::Running | Field::Name, ..)))
            })
            .map(|(_, c)| c.clone())
            .collect();
        columns
    }

    fn uses(&self, i: usize) -> bool {
        self.names.contains(&i)
            || [self.quantity, self.material, self.grain, self.enabled].contains(&Some(i))
            || ([
                self.across,
                self.up,
                self.diameter,
                self.size,
                self.thickness,
            ]
            .iter()
            .flatten())
            .any(|c| c.0 == i)
    }
}

const TITLE_ROW: &str =
    "add a first row that names the columns, such as: name, width, height, quantity";

/// The columns of a list without titles, where they leave no doubt: a name, then
/// a quantity; or a size, then a quantity.
fn untitled(
    rows: &[(usize, Vec<String>)],
    comma: bool,
    drawn: &impl Fn(&str) -> bool,
) -> Result<Columns> {
    let width = rows.iter().map(|r| r.1.len()).max().unwrap_or(0);
    let cells = |i: usize| {
        rows.iter()
            .filter_map(move |r| r.1.get(i))
            .filter(|c| !c.is_empty())
    };
    let (mut names, mut sizes, mut numbers) = (vec![], vec![], vec![]);
    for i in (0..width).filter(|&i| cells(i).next().is_some()) {
        if cells(i).all(|c| length(c, comma).is_some() || count(c, comma).is_some()) {
            numbers.push(i);
        } else if cells(i).all(|c| size(c, comma, 1.0).is_some()) {
            sizes.push(i);
        } else {
            names.push(i);
        }
    }
    let whole = |i: usize| cells(i).all(|c| count(c, comma).is_some());
    let mut columns = Columns {
        names,
        ..Default::default()
    };
    let at = |i: usize| Some((i, None));
    match (&sizes[..], &numbers[..]) {
        ([], []) => {}
        ([], &[n]) if !columns.names.is_empty() && whole(n) => columns.quantity = Some(n),
        (&[s], []) => columns.size = at(s),
        (&[s], &[n]) if whole(n) => (columns.size, columns.quantity) = (at(s), Some(n)),
        ([], &[w, h] | &[w, h, _]) => {
            // "bracket, 4, 3" may be a quantity and a thickness.
            ensure!(
                !columns.names.iter().any(|&i| cells(i).any(|c| drawn(c))),
                "which numbers are the quantity? {TITLE_ROW}"
            );
            (columns.across, columns.up) = (at(w), at(h));
            if let Some(&n) = numbers.get(2) {
                let value = |c: &String| length(c, comma).map_or(0.0, |v| v.0);
                let most = |i: usize| cells(i).map(value).fold(0.0, f64::max);
                let least = |i: usize| cells(i).map(value).fold(f64::INFINITY, f64::min);
                // "4, 600, 300" is a quantity and a size, not 300 of 4 x 600.
                ensure!(
                    whole(n) && !(whole(w) && most(w) < least(n)),
                    "which number is the quantity? {TITLE_ROW}"
                );
                columns.quantity = Some(n);
            }
        }
        _ => bail!("the columns are not clear: {TITLE_ROW}"),
    }
    Ok(columns)
}

/// One row, before it is known which part it means.
struct Row {
    line: usize,
    text: String,
    names: Vec<String>,
    quantity: Result<u32, String>,
    /// Whether the list has quantities, but none for this row.
    uncounted: bool,
    /// The shape in mm, or why the size cannot be used; none without a size.
    shape: Option<Result<Shape, String>>,
    board: String,
    grain: Option<Grain>,
}

/// `bracket x4`, `4 x bracket`, `600x300 4`: a line without separators.
fn typed(line: usize, text: &str, comma: bool, unit_mm: f64, drawn: &impl Fn(&str) -> bool) -> Row {
    let row = |names, quantity, shape| Row {
        line,
        text: text.to_owned(),
        names,
        quantity,
        uncounted: false,
        shape,
        board: String::new(),
        grain: None,
    };
    if drawn(text) {
        return row(vec![text.to_owned()], Ok(1), None);
    }
    // "600 x 300" is one word.
    let mut words: Vec<String> = vec![];
    for word in text.split_whitespace() {
        let sign = |w: &str| matches!(w, "x" | "×" | "X" | "*" | "by");
        let number = |w: &str| w.starts_with(|c: char| c.is_ascii_digit());
        let joins = words.len() > 1
            && sign(&words[words.len() - 1])
            && number(&words[words.len() - 2])
            && number(word);
        // Nor is the unit in "600 x 300 mm" a name.
        let unit = matches!(
            word.to_lowercase().as_str(),
            "mm" | "cm" | "m" | "in" | "inch" | "inches" | "ft"
        );
        if joins {
            words.pop();
            let first = words.pop().unwrap_or_default();
            words.push(format!("{first}x{word}"));
        } else if let Some(last) = words.last_mut().filter(|w| unit && number(w)) {
            last.push_str(word);
        } else {
            words.push(word.to_owned());
        }
    }
    let mut quantity = 1;
    if words.len() > 1 {
        if let Some(n) = words.last().and_then(|w| count(w, comma)) {
            quantity = n;
            words.pop();
        } else if let Some(n) = count(&words[0], comma) {
            quantity = n;
            words.remove(0);
        }
    }
    let sign = |w: &String| matches!(w.as_str(), "x" | "×" | "X" | "*" | ":" | "-" | "–" | "=");
    while words.len() > 1 && words.last().is_some_and(sign) {
        words.pop();
    }
    while words.len() > 1 && words.first().is_some_and(sign) {
        words.remove(0);
    }
    let found = words.iter().position(|w| size(w, comma, unit_mm).is_some());
    let shape = found.map(|i| match size(&words.remove(i), comma, unit_mm) {
        // 600x300x4: four pieces, or 4 mm thick?
        Some((_, Some(_))) | None => Err(format!("a size has two numbers; {TITLE_ROW}")),
        Some((shape, None)) => Ok(shape),
    });
    let name = words
        .join(" ")
        .trim_end_matches([':', '='])
        .trim()
        .to_owned();
    row(
        if name.is_empty() { vec![] } else { vec![name] },
        Ok(quantity),
        shape,
    )
}

/// Why a cell cannot be used.
fn wrong(text: &str, what: &str) -> String {
    let shape: String = (text.chars().take(10))
        .map(|c| if c.is_ascii_digit() { '0' } else { c })
        .collect();
    if text.starts_with('=') {
        format!(
            "{text:?} is a formula without its result: open the workbook in a spreadsheet program and save it"
        )
    } else if shape == "0000-00-00" {
        format!("{text:?} is a date, not {what}: a spreadsheet makes one of 1/2")
    } else {
        format!("{text:?} is not {what}")
    }
}

fn row(line: usize, cells: &[String], columns: &Columns, comma: bool, unit_mm: f64) -> Option<Row> {
    let cell = |i: Option<usize>| i.and_then(|i| cells.get(i)).map_or("", String::as_str);
    let no = |text: &str| {
        matches!(
            text.to_lowercase().as_str(),
            "" | "0" | "no" | "n" | "none" | "false" | "off" | "-" | "any" | "nein" | "non"
        )
    };
    if columns.enabled.is_some() && no(cell(columns.enabled)) {
        return None;
    }
    let names: Vec<_> = columns
        .names
        .iter()
        .map(|&i| cell(Some(i)).to_owned())
        .filter(|n| !n.is_empty())
        .collect();
    let mm = |at: Option<(usize, Option<f64>)>| {
        at.map(|(i, unit)| (cell(Some(i)), unit))
            .filter(|c| !c.0.is_empty())
            .map(|(text, title)| {
                let lower = text.to_lowercase();
                length(round(&lower).unwrap_or(text), comma)
                    .map(|(v, unit)| v * unit.or(title).unwrap_or(unit_mm))
                    .ok_or_else(|| wrong(text, "a length"))
            })
    };
    let mut thick = mm(columns.thickness).and_then(Result::ok);
    let sized = columns
        .size
        .map(|(i, unit)| (cell(Some(i)), unit))
        .filter(|c| !c.0.is_empty());
    let shape = if let Some((text, unit)) = sized {
        Some(match size(text, comma, unit.unwrap_or(unit_mm)) {
            Some((shape, third)) => {
                thick = thick.or(third);
                Ok(shape)
            }
            None => Err(wrong(text, "a size such as 600x300")),
        })
    } else if let Some(diameter) = mm(columns.diameter) {
        Some(diameter.map(Shape::Disc))
    } else {
        match (mm(columns.across), mm(columns.up)) {
            (None, None) => None,
            (Some(w), Some(h)) => Some(w.and_then(|w| Ok(Shape::Rectangle([w, h?])))),
            _ => Some(Err("a size needs two sides".into())),
        }
    };
    let quantity = match cell(columns.quantity) {
        "" => Ok(1),
        text => count(text, comma)
            .ok_or_else(|| wrong(text, &format!("a quantity from 0 to {MAX_COPIES}"))),
    };
    let thickness = thick.map_or_else(
        || cell(columns.thickness.map(|t| t.0)).to_owned(),
        |t| format!("{} mm", num(t)),
    );
    let board = [thickness.as_str(), cell(columns.material)]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let grain = cell(columns.grain);
    Some(Row {
        line,
        text: cells
            .iter()
            .filter(|c| !c.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(", "),
        names,
        quantity,
        uncounted: columns.quantity.is_some() && cell(columns.quantity).is_empty(),
        shape,
        board,
        grain: (!no(grain)).then(|| match grain.to_lowercase().as_str() {
            "v" | "vertical" | "w" | "width" | "across" | "short" => Grain::Width,
            _ => Grain::Length,
        }),
    })
}

/// The parts that a name in a list may mean, by how sure it is: an id, a name in
/// a drawing, a file with all its parts, and the same without regard to case,
/// ending or the marks between words.
struct Names {
    levels: [HashMap<String, Vec<usize>>; 6],
    /// Names that several files have, or several drawn parts: they mean none of them.
    shared: [HashMap<String, Vec<usize>>; 6],
}

fn loose(name: &str) -> String {
    const ENDINGS: [&str; 10] = [
        ".dxf", ".svg", ".dwg", ".lbrn2", ".lbrn", ".pdf", ".ai", ".step", ".stp", ".sldprt",
    ];
    let lower = name.trim().to_lowercase();
    let stem = ENDINGS
        .iter()
        .find_map(|e| lower.strip_suffix(e))
        .unwrap_or(&lower);
    let words: Vec<_> = stem
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    words.join(" ")
}

impl Names {
    fn new(library: &Library) -> Self {
        let mut levels: [HashMap<String, Vec<usize>>; 6] = Default::default();
        for (i, part) in library.parts.iter().enumerate() {
            let file = library.file_of(part);
            let drawn = part.source.get(file.len() + 1..).unwrap_or("");
            let mut add = |level: usize, name: String| {
                if !name.is_empty() {
                    let parts = levels[level].entry(name).or_default();
                    if !parts.contains(&i) {
                        parts.push(i);
                    }
                }
            };
            add(0, part.id.clone());
            add(1, drawn.to_owned());
            add(3, loose(&part.id));
            add(4, loose(drawn));
            if let Some(name) = &part.name {
                add(1, name.clone());
                add(4, loose(name));
            }
            // A drawing of a leftover is stock, not something to cut out.
            if library.same_as_sheet(part).is_none() {
                // Its name among the others here, and its own, which they may share.
                let report = library.imports.iter().find(|f| f.file == file);
                let given = report.and_then(|f| f.given_name.as_deref());
                for name in [file, given.unwrap_or(own_name(file))] {
                    add(2, name.to_owned());
                    add(2, name.rsplit_once('.').map_or(name, |f| f.0).to_owned());
                    add(5, loose(name));
                }
            }
        }
        let mut shared: [HashMap<String, Vec<usize>>; 6] = Default::default();
        let file = |i: usize| library.file_of(&library.parts[i]);
        for (level, names) in levels.iter_mut().enumerate() {
            // Several parts share a layer's name; a file's name means all its parts.
            let one = |parts: &Vec<usize>| match level {
                0 => true,
                2 | 5 => parts.iter().all(|&i| file(i) == file(parts[0])),
                _ => parts.len() == 1,
            };
            let several: Vec<_> = (names.iter())
                .filter(|(_, parts)| !one(parts))
                .map(|(name, _)| name.clone())
                .collect();
            for name in several {
                let parts = names.remove(&name).unwrap_or_default();
                shared[level].insert(name, parts);
            }
        }
        Self { levels, shared }
    }

    fn find(&self, name: &str) -> Option<&[usize]> {
        let (exact, loose) = (name.trim(), loose(name));
        for (level, names) in self.levels.iter().enumerate() {
            let name = if level < 3 { exact } else { &loose };
            if let Some(parts) = names.get(name) {
                return Some(parts);
            }
            // The name of several files, which a less exact reading would guess at.
            if matches!(level, 2 | 5) && self.shared[level].contains_key(name) {
                return None;
            }
        }
        None
    }

    /// All parts of the files that share a name, where it means none of them.
    fn of_files(&self, name: &str) -> Option<&[usize]> {
        if self.find(name).is_some() {
            return None;
        }
        let exact = self.shared[2].get(name.trim());
        exact
            .or_else(|| self.shared[5].get(&loose(name)))
            .map(Vec::as_slice)
    }

    /// Why a name that several files or parts have means none of them, and what to
    /// write instead.
    fn unclear(&self, library: &Library, name: &str) -> Option<String> {
        if self.find(name).is_some() {
            return None;
        }
        let ids = |parts: &[usize]| {
            let ids: Vec<_> = parts.iter().map(|&i| library.parts[i].id.clone()).collect();
            some(&ids)
        };
        if let Some(parts) = self.of_files(name) {
            let mut files: Vec<String> = vec![];
            for &i in parts {
                let file = library.file_of(&library.parts[i]);
                if !files.iter().any(|f| f == file) {
                    files.push(file.to_owned());
                }
            }
            let what = format!("{} drawings are called {name:?}", files.len());
            return Some(if files.iter().all(|f| self.find(f).is_some()) {
                format!("{what}; write which one: {}", some(&files))
            } else {
                format!("{what}; write the id of its part: {}", ids(parts))
            });
        }
        let parts = self.shared[1].get(name.trim()).or_else(|| {
            let loose = loose(name);
            self.shared[3].get(&loose).or(self.shared[4].get(&loose))
        })?;
        Some(format!(
            "{} parts are called {name:?}; write the id of one: {}",
            parts.len(),
            ids(parts)
        ))
    }
}

/// A rectangle or a disc as an imported part.
fn shape_part(id: String, source: String, shape: Shape, tolerance: f64) -> Result<LibraryPart> {
    let (w, h, element) = match shape {
        Shape::Rectangle([w, h]) => (w, h, format!(r#"rect width="{w}" height="{h}""#)),
        Shape::Disc(d) => (
            d,
            d,
            format!(r#"circle cx="{0}" cy="{0}" r="{0}""#, d / 2.0),
        ),
    };
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}mm" height="{h}mm" viewBox="0 0 {w} {h}"><{element} fill="none" stroke="#000000"/></svg>"##
    );
    let options = ImportOptions {
        tolerance,
        ..Default::default()
    };
    let part = import_svg(&svg, &options)?
        .parts
        .into_iter()
        .next()
        .context("a shape has an outline")?;
    Ok(LibraryPart::imported(id, source, part))
}

impl Library {
    /// The parts that a name means: an id, a name in a drawing, or a file with all
    /// its parts, whatever the case, the file's ending and the marks between words.
    /// None if several files share the name: [`Library::unclear`] says which.
    pub fn named(&self, name: &str) -> Vec<&LibraryPart> {
        let found = Names::new(self).find(name).map(<[usize]>::to_vec);
        found
            .into_iter()
            .flatten()
            .map(|i| &self.parts[i])
            .collect()
    }

    /// Why a name that several drawings or parts have means none of them, in words.
    pub fn unclear(&self, name: &str) -> Option<String> {
        Names::new(self).unclear(self, name)
    }

    /// Read the parts list of these drawings for requests that name no parts, and
    /// say how it was read in the library's messages. A list with rows that mean
    /// nothing is refused unless they may be skipped, and so is one with parts of
    /// several materials.
    pub fn set_list(
        &mut self,
        file: &str,
        list: &ListText,
        options: &ListOptions,
        skip_unusable: bool,
    ) -> Result<()> {
        let report = self.add_list(file, &list.text, options)?;
        report.check(file, skip_unusable)?;
        let notes = list.notes.iter().map(|note| format!("{file}: {note}"));
        self.warnings.extend(notes.chain(report.messages(file)));
        self.listed = report.parts;
        Ok(())
    }

    /// Add what a parts list asks for. A row that names a part, by its id, its
    /// name in the drawing or its file, sets the quantity of that part, or of all
    /// parts of the file. Another row with a size becomes a rectangle or a disc of
    /// the library. The report has the parts and quantities for a request, and the
    /// rows that mean nothing here. A list of the same name replaces its shapes.
    ///
    /// Where every row has a size and none names a part, the drawings are parts of the
    /// job too, one of each for every set, unless the list has several materials.
    pub fn add_list(
        &mut self,
        file: &str,
        text: &str,
        options: &ListOptions,
    ) -> Result<ListReport> {
        ensure!(
            options.unit_mm.is_finite() && options.unit_mm > 0.0,
            "a list's unit must be a length in mm"
        );
        ensure!(
            (1..=MAX_COPIES).contains(&options.sets),
            "the number of sets must be 1 to {MAX_COPIES}"
        );
        let file = file.replace('#', " ");
        let own = format!("{file}#");
        self.parts.retain(|p| !p.source.starts_with(&own));
        let names = Names::new(self);
        let drawn = |name: &str| names.find(name).is_some() || names.of_files(name).is_some();
        let (separator, mut table) = table(text);
        ensure!(!table.is_empty(), "{file} has no rows");
        ensure!(
            table.len() <= MAX_ROWS,
            "{file} has {} rows; a list can have {MAX_ROWS}",
            table.len()
        );
        let comma = decimal_comma(&table);
        let titles = table.iter().take(20).position(|(_, cells)| {
            let known = cells.iter().filter(|c| title(c).is_some()).count();
            let filled = cells.iter().filter(|c| !c.is_empty()).count();
            // "Part,Qty" are titles beside a drawing called part.dxf, too.
            let only = known > 1 && known == filled;
            known > 0
                && (known > 1 || filled == 1)
                && (only || !cells.iter().any(|c| drawn(c) || length(c, comma).is_some()))
        });
        let head = titles.map(|at| table.drain(..=at).next_back().expect("the row found").1);
        let mut notes = vec![];
        let (columns, read) = if separator.is_none() {
            ("one part on each line".to_owned(), None)
        } else {
            let columns = match &head {
                Some(cells) => Columns::titled(cells),
                None => untitled(&table, comma, &drawn)?,
            };
            (columns.describe(head.as_deref()), Some(columns))
        };
        if let Some(unused) = read.as_ref().map(|c| &c.unused).filter(|u| !u.is_empty()) {
            notes.push(format!("not used: {}", unused.join(", ")));
        }
        let mut rows: Vec<Row> = (table.iter())
            .filter_map(|(line, cells)| match &read {
                Some(columns) => row(*line, cells, columns, comma, options.unit_mm),
                None => Some(typed(
                    *line,
                    &cells.join(" "),
                    comma,
                    options.unit_mm,
                    &drawn,
                )),
            })
            .collect();
        let counted = read.as_ref().is_some_and(|c| c.quantity.is_some());
        let mut headings = vec![];
        rows.retain(|row| {
            let Some(name) = row.names.first() else {
                return true;
            };
            let known = row.names.iter().any(|n| drawn(n));
            let total = matches!(
                name.to_lowercase().trim_end_matches(':'),
                "total" | "totals" | "sum" | "subtotal" | "summe" | "gesamt"
            );
            // A line between the rows, such as "Base units", has only a name.
            let heading = counted && row.shape.is_none() && row.text == *name;
            if heading && !known && !total {
                headings.push(name.clone());
            }
            known || row.shape.is_some() || !(total || heading)
        });
        if !headings.is_empty() {
            notes.push(format!(
                "taken as headings, without a quantity: {}",
                some(&headings)
            ));
        }
        // Also those of other materials, whose drawings are not missing here.
        let named: HashSet<usize> = rows
            .iter()
            .filter_map(|r| r.names.iter().find_map(|n| names.find(n)))
            .flatten()
            .copied()
            .collect();
        let names_drawings = !named.is_empty() || rows.iter().any(|r| r.shape.is_none());
        let mut boards: Vec<String> = vec![];
        for row in &mut rows {
            match boards
                .iter()
                .find(|b| b.to_lowercase() == row.board.to_lowercase())
            {
                Some(same) => row.board.clone_from(same),
                None => boards.push(row.board.clone()),
            }
        }
        let one_material = boards.len() < 2;
        if let Some(wanted) = &options.material {
            let board = pick(&boards, wanted)?;
            rows.retain(|r| r.board == board);
            if boards.len() > 1 {
                notes.push(format!(
                    "only the parts of {board:?}; the list also has {}",
                    some(
                        &boards
                            .iter()
                            .filter(|b| **b != board)
                            .cloned()
                            .collect::<Vec<_>>()
                    )
                ));
            }
            boards = vec![board];
        }
        struct Wanted {
            id: String,
            quantity: u32,
            grain: Option<Grain>,
            board: String,
        }
        let mut wanted: Vec<Wanted> = vec![];
        let mut shapes: Vec<(String, String, Shape, String)> = vec![];
        let imported = self.parts.len();
        let mut taken: HashSet<String> = self.parts.iter().map(|p| p.id.clone()).collect();
        let (mut added, mut problems, mut uncounted, mut none) = (vec![], vec![], vec![], 0);
        for row in rows {
            let mut refuse = |reason: String| {
                problems.push(ListProblem {
                    line: row.line,
                    row: row.text.clone(),
                    reason,
                });
            };
            if let Some(formula) = row.names.iter().find(|n| n.starts_with('=')) {
                refuse(wrong(formula, "a name"));
                continue;
            }
            let quantity = match &row.quantity {
                Ok(quantity) => *quantity,
                Err(reason) => {
                    refuse(reason.clone());
                    continue;
                }
            };
            let meant = row.names.iter().find_map(|n| names.find(n));
            if let Some(why) = (meant.is_none())
                .then(|| row.names.iter().find_map(|n| names.unclear(self, n)))
                .flatten()
            {
                refuse(why);
                continue;
            }
            let ids: Vec<String> = if let Some(parts) = meant {
                parts.iter().map(|&i| self.parts[i].id.clone()).collect()
            } else {
                let shape = match row.shape {
                    Some(Ok(shape)) => shape,
                    Some(Err(reason)) => {
                        refuse(reason);
                        continue;
                    }
                    None => {
                        refuse(match row.names.first() {
                            Some(name) => {
                                format!("no part is called {name:?}, and the row has no size")
                            }
                            None => "the row has neither a name nor a size".into(),
                        });
                        continue;
                    }
                };
                // 24 in is 609.6 mm, not 609.5999999999999.
                let tidy = |v: f64| (v * 1e6).round() / 1e6;
                let (shape, words) = match shape {
                    Shape::Rectangle([w, h]) => {
                        let (w, h) = (tidy(w), tidy(h));
                        (Shape::Rectangle([w, h]), format!("{}x{}", num(w), num(h)))
                    }
                    Shape::Disc(d) => (Shape::Disc(tidy(d)), format!("⌀{}", num(tidy(d)))),
                };
                let sides = match shape {
                    Shape::Rectangle(sides) => sides,
                    Shape::Disc(d) => [d, d],
                };
                if !sides.iter().all(|s| SIDES.contains(s)) {
                    refuse(format!(
                        "a size of {words} mm is outside {} to {} mm",
                        SIDES.start(),
                        SIDES.end()
                    ));
                    continue;
                }
                if self.lightburn.is_some() {
                    refuse("a LightBurn project is written with its own shapes only: draw this part in it, or nest it as a job of its own".into());
                    continue;
                }
                if quantity == 0 {
                    none += 1;
                    continue;
                }
                let name = row.names.first().cloned().unwrap_or_else(|| words.clone());
                let same = shapes
                    .iter()
                    .find(|s| s.1 == name && s.2 == shape && s.3 == row.board);
                vec![match same {
                    Some(same) => same.0.clone(),
                    None => {
                        let id = [name.clone(), format!("{name} {words}")]
                            .into_iter()
                            .chain((2..).map(|n| format!("{name}-{n}")))
                            .find(|id| !taken.contains(id))
                            .expect("an unused id");
                        taken.insert(id.clone());
                        shapes.push((id.clone(), name, shape, row.board.clone()));
                        added.push(id.clone());
                        let kind = if matches!(shape, Shape::Disc(_)) {
                            "circle"
                        } else {
                            "rect"
                        };
                        self.parts.push(shape_part(
                            id.clone(),
                            format!("{own}{kind}-{}", row.line),
                            shape,
                            self.tolerance,
                        )?);
                        id
                    }
                }]
            };
            none += u32::from(quantity == 0);
            if row.uncounted {
                uncounted.push(row.names.first().unwrap_or(&ids[0]).clone());
            }
            for id in ids {
                match wanted
                    .iter_mut()
                    .find(|w| w.id == id && w.board == row.board)
                {
                    Some(w) => {
                        w.quantity = w.quantity.saturating_add(quantity);
                        w.grain = w.grain.or(row.grain);
                    }
                    None => wanted.push(Wanted {
                        id,
                        quantity,
                        grain: row.grain,
                        board: row.board.clone(),
                    }),
                }
            }
        }
        if none > 0 {
            notes.push(format!(
                "{none} {} quantity 0 and {} left out",
                if none == 1 { "row has" } else { "rows have" },
                if none == 1 { "is" } else { "are" }
            ));
        }
        if !uncounted.is_empty() {
            notes.push(format!(
                "without a quantity, so taken as 1: {}",
                some(&uncounted)
            ));
        }
        wanted.retain(|w| w.quantity > 0);
        let part = |w: &Wanted| ListedPart {
            id: w.id.clone(),
            quantity: w.quantity.saturating_mul(options.sets),
            grain: w.grain,
        };
        let mut parts: Vec<ListedPart> = vec![];
        for w in &wanted {
            match parts.iter_mut().find(|p| p.id == w.id) {
                Some(same) => same.quantity = same.quantity.saturating_add(part(w).quantity),
                None => parts.push(part(w)),
            }
        }
        let mut unlisted: Vec<String> = (self.parts[..imported].iter().enumerate())
            .filter(|(i, p)| !named.contains(i) && self.same_as_sheet(p).is_none())
            .map(|(_, p)| p.id.clone())
            .collect();
        let mut beside = vec![];
        if !names_drawings && one_material {
            std::mem::swap(&mut beside, &mut unlisted);
        }
        parts.extend(beside.iter().map(|id| ListedPart {
            id: id.clone(),
            quantity: options.sets,
            grain: None,
        }));
        let boards: Vec<_> = (boards.into_iter())
            .map(|label| ListBoard {
                parts: wanted
                    .iter()
                    .filter(|w| w.board == label)
                    .map(part)
                    .collect(),
                label,
            })
            .filter(|b| !b.parts.is_empty())
            .collect();
        Ok(ListReport {
            columns,
            boards: if boards.len() > 1 { boards } else { vec![] },
            beside,
            unlisted,
            parts,
            added,
            problems,
            notes,
        })
    }
}

/// The one board that `wanted` names: its label, or some words of it.
fn pick(boards: &[String], wanted: &str) -> Result<String> {
    let lower = wanted.trim().to_lowercase();
    let whole: Vec<_> = boards
        .iter()
        .filter(|b| b.to_lowercase() == lower)
        .collect();
    let some_words = |b: &&String| {
        lower
            .split_whitespace()
            .all(|w| b.to_lowercase().split_whitespace().any(|v| v == w))
    };
    let found = if whole.is_empty() {
        boards.iter().filter(some_words).collect()
    } else {
        whole
    };
    match found[..] {
        [board] => Ok(board.clone()),
        [] => bail!(
            "the list has no material {wanted:?}; it has {}",
            some(boards)
        ),
        _ => bail!(
            "several materials of the list fit {wanted:?}: {}",
            found
                .iter()
                .map(|b| format!("{b:?}"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// The first few of a list, in words.
fn some(items: &[String]) -> String {
    let shown: Vec<_> = items
        .iter()
        .take(8)
        .map(|i| {
            if i.is_empty() {
                "(none)".to_owned()
            } else {
                format!("{i:?}")
            }
        })
        .collect();
    match items.len() - shown.len() {
        0 => shown.join(", "),
        n => format!("{} and {n} more", shown.join(", ")),
    }
}

impl Columns {
    fn describe(&self, head: Option<&[String]>) -> String {
        let called = |i: usize| match head {
            Some(cells) => format!("{:?}", cells[i]),
            None => format!("column {}", i + 1),
        };
        let mut out = vec![];
        if let Some(&name) = self.names.first() {
            out.push(format!("name from {}", called(name)));
        }
        let size = match (self.size, self.diameter, self.across, self.up) {
            (Some(s), ..) => Some(called(s.0)),
            (_, Some(d), ..) => Some(format!("the diameter {}", called(d.0))),
            (_, _, Some(w), Some(h)) => Some(format!("{} × {}", called(w.0), called(h.0))),
            _ => None,
        };
        out.extend(size.map(|s| format!("size from {s}")));
        out.extend(
            self.quantity
                .map(|q| format!("quantity from {}", called(q))),
        );
        out.extend(
            self.thickness
                .map(|t| format!("thickness from {}", called(t.0))),
        );
        out.extend(
            self.material
                .map(|m| format!("material from {}", called(m))),
        );
        out.extend(self.grain.map(|g| format!("grain from {}", called(g))));
        out.join(", ")
    }
}

impl ListReport {
    /// How the list was read, in words.
    pub fn messages(&self, file: &str) -> Vec<String> {
        let copies: u64 = self.parts.iter().map(|p| u64::from(p.quantity)).sum();
        let mut read = format!(
            "{file}: {copies} parts of {} kinds; {}",
            self.parts.len(),
            self.columns
        );
        for note in &self.notes {
            read += &format!("; {note}");
        }
        let mut out = vec![read];
        if !self.beside.is_empty() {
            out.push(format!(
                "{file}: names no drawing, so these are nested too: {}",
                some(&self.beside)
            ));
        }
        if !self.unlisted.is_empty() {
            out.push(format!(
                "{file}: not on the list, so not nested: {}",
                some(&self.unlisted)
            ));
        }
        out.extend(
            (self.problems.iter())
                .map(|p| format!("{file}: LEFT OUT line {} ({}): {}", p.line, p.row, p.reason)),
        );
        out
    }

    /// For a run that asks nothing: refuse a list whose rows would be missing, or
    /// whose materials would share sheets.
    pub fn check(&self, file: &str, skip_unusable: bool) -> Result<(), ListRefused> {
        if !skip_unusable && !self.problems.is_empty() {
            let shown: Vec<_> = (self.problems.iter().take(8))
                .map(|p| format!("line {} ({}): {}", p.line, p.row, p.reason))
                .collect();
            let more = self.problems.len() - shown.len();
            return Err(ListRefused::Rows(format!(
                "{file}: {}. {}{}",
                match self.problems.len() {
                    1 => "1 row cannot be used, so its part would be missing".to_owned(),
                    n => format!("{n} rows cannot be used, so their parts would be missing"),
                },
                shown.join("; "),
                if more > 0 {
                    format!("; and {more} more")
                } else {
                    String::new()
                }
            )));
        }
        if !self.boards.is_empty() {
            let board = |b: &ListBoard| {
                let copies: u64 = b.parts.iter().map(|p| u64::from(p.quantity)).sum();
                let label = if b.label.is_empty() {
                    "no material"
                } else {
                    &b.label
                };
                format!(
                    "{label} ({copies} part{})",
                    if copies == 1 { "" } else { "s" }
                )
            };
            return Err(ListRefused::Materials(format!(
                "{file} has parts of {} materials, which need sheets of their own: {}",
                self.boards.len(),
                self.boards.iter().map(board).collect::<Vec<_>>().join(", ")
            )));
        }
        if self.parts.is_empty() {
            return Err(ListRefused::Empty(format!("{file} asks for no parts")));
        }
        Ok(())
    }
}

/// Why a list cannot be nested as it is, in words; each surface adds its own way
/// out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListRefused {
    /// Some rows cannot be used: correct them, or skip them.
    Rows(String),
    /// It has several materials: choose one.
    Materials(String),
    Empty(String),
}

impl std::fmt::Display for ListRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::Rows(text) | Self::Materials(text) | Self::Empty(text)) = self;
        f.write_str(text)
    }
}

impl std::error::Error for ListRefused {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Request;

    /// Two drawings: one with a part, one with two that have names.
    fn drawings() -> Library {
        let svg = |shapes: &str| {
            format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="100mm" viewBox="0 0 200 100">{shapes}</svg>"#
            )
        };
        let files = [
            (
                "Bracket A.svg".to_owned(),
                svg(r#"<rect width="40" height="20"/>"#),
            ),
            (
                "kit.svg".to_owned(),
                svg(
                    r#"<rect id="lid" width="50" height="30"/><rect id="base" x="60" width="50" height="40"/>"#,
                ),
            ),
        ];
        Library::import(&files, &ImportOptions::default()).unwrap()
    }

    fn read(library: &mut Library, text: &str) -> ListReport {
        library
            .add_list("list.csv", text, &ListOptions::default())
            .unwrap()
    }

    fn refused(text: &str) -> String {
        let error = drawings().add_list("list.csv", text, &ListOptions::default());
        format!("{:#}", error.unwrap_err())
    }

    /// What is wanted, as `id ×quantity`, with the size of parts from the list.
    fn asked(library: &Library, parts: &[ListedPart]) -> Vec<String> {
        let sized = |p: &ListedPart| {
            let part = library.parts.iter().find(|q| q.id == p.id).unwrap();
            let [x0, y0, x1, y1] = part.bounds_mm;
            // A disc's outline is within 0.01 mm of the circle.
            let tidy = |v: f64| (v * 20.0).round() / 20.0;
            let own = part.source.starts_with("list.csv#");
            let size = if own {
                format!(" {}x{}", tidy(x1 - x0), tidy(y1 - y0))
            } else {
                String::new()
            };
            format!("{}{size} ×{}", p.id, p.quantity)
        };
        parts.iter().map(sized).collect()
    }

    /// The parts a list gives in a library without drawings.
    fn alone(text: &str) -> Vec<String> {
        let mut library = Library::import(&[], &ImportOptions::default()).unwrap();
        let report = read(&mut library, text);
        assert_eq!(report.problems, [], "{text}");
        asked(&library, &report.parts)
    }

    #[test]
    fn a_cut_list_becomes_rectangles_with_their_quantities() {
        let mut library = Library::import(&[], &ImportOptions::default()).unwrap();
        let text = "Part,Length,Width,Qty,Edge banding\nSide,720,560,2,1 long\nShelf,564,540,3,\n";
        let report = read(&mut library, text);
        assert_eq!(
            asked(&library, &report.parts),
            ["Side 720x560 ×2", "Shelf 564x540 ×3"]
        );
        assert_eq!(report.added, ["Side", "Shelf"]);
        assert_eq!(library.parts[0].source, "list.csv#rect-2");
        assert_eq!(
            report.columns,
            r#"name from "Part", size from "Length" × "Width", quantity from "Qty""#
        );
        assert_eq!(report.notes, ["not used: Edge banding"]);
        report.check("list.csv", false).unwrap();
        // Read again after a change, the list replaces its own shapes.
        let report = read(&mut library, "Part,Length,Width,Qty\nSide,700,560,1\n");
        assert_eq!(asked(&library, &report.parts), ["Side 700x560 ×1"]);
        assert_eq!(library.parts.len(), 1);
    }

    #[test]
    fn lists_are_read_as_spreadsheets_of_many_countries_write_them() {
        for (text, parts) in [
            // German Excel: semicolons and decimal commas.
            (
                "Teil;Länge (mm);Breite (mm);Anzahl\r\nSeite;1.220,5;560;2\r\n",
                vec!["Seite 1220.5x560 ×2"],
            ),
            (
                "sep=;\nNom;Longueur;Largeur;Quantité\nCôté;720,5;560;2\n",
                vec!["Côté 720.5x560 ×2"],
            ),
            // Cells pasted from a sheet in inches.
            (
                "Part\tL (in)\tW (in)\tQty\nSide\t23 1/2\t12¾\"\t2\n",
                vec!["Side 596.9x323.85 ×2"],
            ),
            // A size in one cell, a title that states the unit, thousands and quotes.
            (
                "Name,Size (cm),Pcs\n\"Top, left\",\"120.5 x 60\",4 pcs\n",
                vec!["Top, left 1205x600 ×4"],
            ),
            (
                "Name,L,W,Qty\nA,\"1,220\",\"2,440.5\",1\n",
                vec!["A 1220x2440.5 ×1"],
            ),
            ("Name|Diameter|Qty\nFoot|Ø 50|8\n", vec!["Foot 50x50 ×8"]),
            // Title and blank lines above, a heading between, a total below.
            (
                "Kitchen 4,,,\n,,,\nPart,W,H,Qty\nBase units,,,\nSide,560,720,2\nTotal,,,2\n",
                vec!["Side 560x720 ×2"],
            ),
            // No titles: a name, two sides and a quantity.
            (
                "Side, 720, 560, 2\nBack, 700, 540, 1",
                vec!["Side 720x560 ×2", "Back 700x540 ×1"],
            ),
            // Typed: one part on each line.
            (
                "600x300 4\n600 x 300 mm\n2x Shelf 400x200\nØ50 x8",
                vec!["600x300 600x300 ×5", "Shelf 400x200 ×2", "⌀50 50x50 ×8"],
            ),
            // The same name for two sizes, and the same row twice.
            (
                "name,width,height,qty\nRail,500,80,2\nRail,400,80,2\nRail,500,80,1\n",
                vec!["Rail 500x80 ×3", "Rail 400x80 400x80 ×2"],
            ),
        ] {
            assert_eq!(alone(text), parts, "{text}");
        }
    }

    #[test]
    fn a_row_finds_its_part_by_id_drawn_name_or_file() {
        let mut library = drawings();
        for (name, parts) in [
            ("Bracket A-1", vec!["Bracket A-1 ×4"]),
            ("bracket_a.dxf", vec!["Bracket A-1 ×4"]),
            ("LID", vec!["kit-1 ×4"]),
            ("kit", vec!["kit-1 ×4", "kit-2 ×4"]),
        ] {
            let report = read(&mut library, &format!("Part,Qty\n{name},4\n"));
            assert_eq!(asked(&library, &report.parts), parts, "{name}");
            assert_eq!(
                (report.added.len(), report.unlisted.len()),
                (0, 3 - parts.len())
            );
        }
        // A drawing's part stays as drawn even if the list has a size for it.
        let report = read(
            &mut library,
            "Part,Length,Width,Qty\nbase,1,1,2\nSpacer,30,20,6\n",
        );
        assert_eq!(
            asked(&library, &report.parts),
            ["kit-2 ×2", "Spacer 30x20 ×6"]
        );
        assert_eq!(report.unlisted, ["Bracket A-1", "kit-1"]);
        // Lines without separators, with a name of two words.
        let report = read(&mut library, "Bracket A x4\n2 lid\n");
        assert_eq!(
            asked(&library, &report.parts),
            ["Bracket A-1 ×4", "kit-1 ×2"]
        );
    }

    #[test]
    fn titles_are_titles_also_beside_a_drawing_with_the_name_of_one() {
        let files = [(
            "part.svg".to_owned(),
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="50mm" height="50mm" viewBox="0 0 50 50"><rect width="40" height="20"/></svg>"#
                .to_owned(),
        )];
        let mut library = Library::import(&files, &ImportOptions::default()).unwrap();
        for text in [
            "Part,Qty\npart,4\n",
            "part;4\n",
            "Part\tMaterial\tQty\npart\t\t4\n",
        ] {
            let report = read(&mut library, text);
            assert_eq!(asked(&library, &report.parts), ["part-1 ×4"], "{text}");
            assert_eq!(report.problems, [], "{text}");
        }
    }

    #[test]
    fn a_request_without_parts_nests_what_the_list_asks_for() {
        let mut library = drawings();
        let list = "Part,L,W,Qty\nlid,,,2\nSpacer,30,20,6\nGusset,,,1\n";
        let options = ListOptions {
            sets: 2,
            ..Default::default()
        };
        let list = list.to_owned().into();
        assert!(
            library
                .set_list("list.csv", &list, &options, false)
                .is_err()
        );
        library.set_list("list.csv", &list, &options, true).unwrap();
        assert_eq!(
            asked(&library, &library.listed),
            ["kit-1 ×4", "Spacer 30x20 ×12"]
        );
        let messages = &library.warnings[library.warnings.len() - 3..];
        assert!(
            messages[0].starts_with(
                r#"list.csv: 16 parts of 2 kinds; name from "Part", size from "L" × "W""#
            ),
            "{messages:?}"
        );
        assert_eq!(
            messages[1],
            r#"list.csv: not on the list, so not nested: "Bracket A-1", "kit-2""#
        );
        assert!(
            messages[2].starts_with("list.csv: LEFT OUT line 4 (Gusset, 1): no part is called")
        );
        // Read back as a saved library is.
        let library: Library =
            serde_json::from_str(&serde_json::to_string(&library).unwrap()).unwrap();
        let mut request: Request = serde_json::from_value(
            serde_json::json!({"sheets": [{"width_mm": 600, "height_mm": 400}]}),
        )
        .unwrap();
        let copies = |r: &Request| {
            r.job(&library)
                .unwrap()
                .0
                .parts
                .iter()
                .map(|p| p.quantity)
                .collect::<Vec<_>>()
        };
        assert_eq!(copies(&request), [4, 12]);
        // Parts of the request's own come before the list's.
        request.parts = vec![library.listed[1].wanted(false)];
        assert_eq!(copies(&request), [12]);
        // 0 leaves a part out this time.
        request.parts.push(library.listed[0].wanted(false));
        request.parts[1].quantity = 0;
        assert_eq!(copies(&request), [12]);
        request.parts[0].quantity = 0;
        let refused = request.job(&library).unwrap_err().to_string();
        assert_eq!(refused, "nothing to nest: every part's quantity is 0");
        let named = |name: &str| {
            library
                .named(name)
                .iter()
                .map(|p| p.id.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            (named("KIT.dxf"), named("base"), named("spacer")),
            (vec!["kit-1", "kit-2"], vec!["kit-2"], vec!["Spacer"])
        );
        assert!(named("rail").is_empty());
    }

    #[test]
    fn rows_that_mean_nothing_are_named_not_dropped() {
        let mut library = drawings();
        let text = "Part,Width,Height,Qty\nlid,,,2\nGusset,,,3\nSide,720,,1\nTop,wide,20,1\nFoot,20,20,2.5\nCap,20,20,0\n\
            Rail,2026-01-02,20,1\nBar,20,20,=A1\n=A2,20,20,1\nPeg,20,20,\n";
        let report = read(&mut library, text);
        assert_eq!(asked(&library, &report.parts), ["kit-1 ×2", "Peg 20x20 ×1"]);
        let problems: Vec<_> = report
            .problems
            .iter()
            .map(|p| format!("{}: {}", p.line, p.reason))
            .collect();
        assert_eq!(
            problems,
            [
                r#"3: no part is called "Gusset", and the row has no size"#,
                "4: a size needs two sides",
                r#"5: "wide" is not a length"#,
                r#"6: "2.5" is not a quantity from 0 to 10000"#,
                r#"8: "2026-01-02" is a date, not a length: a spreadsheet makes one of 1/2"#,
                r#"9: "=A1" is a formula without its result: open the workbook in a spreadsheet program and save it"#,
                r#"10: "=A2" is a formula without its result: open the workbook in a spreadsheet program and save it"#,
            ]
        );
        assert_eq!(
            report.notes,
            [
                "1 row has quantity 0 and is left out",
                r#"without a quantity, so taken as 1: "Peg""#
            ]
        );
        let refusal = format!("{:#}", report.check("list.csv", false).unwrap_err());
        assert!(
            refusal.contains("7 rows cannot be used") && refusal.contains("line 3 (Gusset, 3)"),
            "{refusal}"
        );
        report.check("list.csv", true).unwrap();
    }

    #[test]
    fn a_list_that_can_be_read_two_ways_is_refused() {
        // A quantity and two sides, or two sides and a quantity?
        assert!(
            refused("Side,4,600,300\nBack,2,500,300")
                .contains("which number is the quantity? add a first row")
        );
        // A drawn part, a quantity and a thickness?
        assert!(refused("lid,4,3\nbase,2,3").contains("which numbers are the quantity?"));
        assert!(refused("a,1,2,3,4,5").contains("the columns are not clear"));
        assert!(refused("\n  \n").contains("list.csv has no rows"));
    }

    #[test]
    fn parts_of_several_materials_do_not_share_a_sheet() {
        let text = "Part,L,W,Thk,Material,Qty\nSide,720,560,18,Birch,2\nBack,700,540,6,birch,1\nDoor,715,300,18,birch,2\n";
        let mut library = Library::import(&[], &ImportOptions::default()).unwrap();
        let report = read(&mut library, text);
        let boards: Vec<_> = report
            .boards
            .iter()
            .map(|b| (b.label.as_str(), b.parts.len()))
            .collect();
        assert_eq!(boards, [("18 mm Birch", 2), ("6 mm birch", 1)]);
        let refusal = format!("{:#}", report.check("list.csv", false).unwrap_err());
        assert!(
            refusal.contains("18 mm Birch (4 parts), 6 mm birch (1 part)"),
            "{refusal}"
        );
        let mut one = |material: &str| {
            let options = ListOptions {
                material: Some(material.into()),
                sets: 3,
                ..Default::default()
            };
            library
                .add_list("list.csv", text, &options)
                .map(|r| (asked(&library, &r.parts), r.boards.len()))
        };
        assert_eq!(
            one("6 mm").unwrap(),
            (vec!["Back 700x540 ×3".to_owned()], 0)
        );
        assert_eq!(
            one("18 mm birch").unwrap().0,
            ["Side 720x560 ×6", "Door 715x300 ×6"]
        );
        assert!(
            format!("{:#}", one("birch").unwrap_err())
                .contains("several materials of the list fit")
        );
        assert!(
            format!("{:#}", one("oak").unwrap_err())
                .contains(r#"no material "oak"; it has "18 mm Birch""#)
        );
    }

    #[test]
    fn grain_runs_along_the_longer_side_of_the_sheet() {
        let mut library = Library::import(&[], &ImportOptions::default()).unwrap();
        let report = read(
            &mut library,
            "Part,L,W,Qty,Grain\nDoor,700,300,2,yes\nRail,60,300,2,width\nBack,690,290,2,none\n",
        );
        library.listed = report.parts;
        let turns = |w: f64, h: f64| {
            let sheet = serde_json::json!({"sheets": [{"width_mm": w, "height_mm": h}]});
            let request: Request = serde_json::from_value(sheet).unwrap();
            let (job, _) = request.job(&library).unwrap();
            let first = |r: &Rotations| match r {
                Rotations::List { degrees } => (degrees.len(), degrees[0]),
                _ => unreachable!(),
            };
            assert_eq!(
                job.parts.iter().map(|p| p.quantity).collect::<Vec<_>>(),
                [2, 2, 2]
            );
            job.parts
                .iter()
                .map(|p| first(&p.rotations))
                .collect::<Vec<_>>()
        };
        assert_eq!(turns(2440.0, 1220.0), [(2, 0.0), (2, 90.0), (4, 0.0)]);
        assert_eq!(turns(1220.0, 2440.0), [(2, 90.0), (2, 0.0), (4, 0.0)]);
    }

    #[test]
    fn a_lists_file_is_read_in_the_encodings_spreadsheets_write() {
        let text = "Teil;Anzahl\nRückwand;2\n";
        let wide = |f: fn(u16) -> [u8; 2], bom: [u8; 2]| {
            bom.into_iter()
                .chain(text.encode_utf16().flat_map(f))
                .collect::<Vec<u8>>()
        };
        let western: Vec<u8> = text.chars().map(|c| u8::try_from(c).unwrap()).collect();
        let marked = [b"\xEF\xBB\xBF", text.as_bytes()].concat();
        for bytes in [
            text.as_bytes().to_vec(),
            marked,
            wide(u16::to_le_bytes, [0xFF, 0xFE]),
            wide(u16::to_be_bytes, [0xFE, 0xFF]),
            western,
        ] {
            assert_eq!(decode_list(&bytes, None).unwrap().text, text);
        }
        let old = decode_list(&[0xD0, 0xCF, 0x11, 0xE0, 0], None).unwrap_err();
        assert!(
            old.to_string()
                .contains("save it as .xlsx without a password")
        );
    }

    #[test]
    fn a_workbook_gives_the_sheet_that_looks_like_a_parts_list() {
        let row = |cells: &str| {
            let cell = |c| format!(r#"<c t="inlineStr"><is><t>{c}</t></is></c>"#);
            format!(
                "<row>{}</row>",
                cells.split(',').map(cell).collect::<String>()
            )
        };
        let sheet = |rows: &[&str]| rows.iter().map(|r| row(r)).collect::<String>();
        let prices = sheet(&["Material,Price", "Birch,40"]);
        // More headings than rows, and commas in them: the cells still count.
        let birch = sheet(&[
            "Kitchen, left",
            "Meyer, 2nd floor",
            "Please cut, sand",
            "Part,Length,Width,Qty",
            "Side,720,560,2",
        ]);
        let back = sheet(&["Part,Length,Width,Qty", "Back,700,540,1"]);
        let bytes = workbook::tests::excel(&[
            ("Prices", "", &prices),
            ("Notes", "", &row("Call the customer")),
            (
                "18 mm",
                "",
                &birch.replace("</t></is></c><c t=\"inlineStr\"><is><t> ", ", "),
            ),
            ("6 mm", "", &back),
        ]);
        let read = |sheet| {
            let list = decode_list(&bytes, sheet)?;
            let mut library = Library::import(&[], &ImportOptions::default())?;
            library.set_list("order.xlsx", &list, &ListOptions::default(), false)?;
            Ok::<_, anyhow::Error>((asked_all(&library), list))
        };
        let (parts, list) = read(None).unwrap();
        assert_eq!(parts, ["Side ×2"]);
        assert_eq!(list.sheet.as_deref(), Some("18 mm"));
        assert_eq!(list.sheets, ["Prices", "Notes", "18 mm", "6 mm"]);
        assert_eq!(
            list.notes,
            [
                r#"read from the sheet "18 mm"; not read: "Prices", "Notes", "6 mm""#,
                r#""6 mm" looks like a parts list too: nest it as a job of its own"#,
            ]
        );
        assert_eq!(read(Some("6 MM")).unwrap().0, ["Back ×1"]);
        let refused = format!("{:#}", read(Some("9 mm")).unwrap_err());
        assert!(
            refused.contains(r#"no sheet "9 mm"; it has "Prices", "Notes", "18 mm", "6 mm""#),
            "{refused}"
        );
    }

    fn asked_all(library: &Library) -> Vec<String> {
        let one = |p: &ListedPart| format!("{} ×{}", p.id, p.quantity);
        library.listed.iter().map(one).collect()
    }

    #[test]
    fn drawings_beside_a_list_of_sizes_are_nested_too() {
        let nested = |text: &str, options: ListOptions| {
            let mut library = drawings();
            let list = text.to_owned().into();
            library.set_list("list.csv", &list, &options, true).unwrap();
            let messages = library.warnings.join("\n");
            (asked_all(&library), messages)
        };
        let sets = ListOptions {
            sets: 3,
            ..Default::default()
        };
        // The list says nothing about the drawings.
        let (parts, messages) = nested("Part,L,W,Qty\nSide,720,560,2\n", sets.clone());
        assert_eq!(parts, ["Side ×6", "Bracket A-1 ×3", "kit-1 ×3", "kit-2 ×3"]);
        assert!(
            messages.contains(
                r#"list.csv: names no drawing, so these are nested too: "Bracket A-1", "kit-1", "kit-2""#
            ),
            "{messages}"
        );
        // It names one of them, or means one that is not there.
        for (row, parts) in [
            ("lid,,,1", vec!["Side ×6", "kit-1 ×3"]),
            ("lid,,,0", vec!["Side ×6"]),
            ("hinge,,,1", vec!["Side ×6"]),
        ] {
            let text = format!("Part,L,W,Qty\nSide,720,560,2\n{row}\n");
            let (nested, messages) = nested(&text, sets.clone());
            assert_eq!(nested, parts, "{row}");
            assert!(messages.contains("not on the list, so not nested"), "{row}");
        }
        // Nobody knows which of two materials a drawing is of.
        let birch = ListOptions {
            material: Some("birch".into()),
            ..Default::default()
        };
        let text = "Part,L,W,Qty,Material\nSide,720,560,2,birch\nTop,720,560,1,oak\n";
        let (parts, messages) = nested(text, birch);
        assert_eq!(parts, ["Side ×2"]);
        assert!(
            messages.contains(r#"only the parts of "birch"; the list also has "oak""#),
            "{messages}"
        );
    }

    #[test]
    fn a_file_name_can_say_how_many() {
        for (name, quantity) in [
            ("bracket_x4.dxf", Some(4)),
            ("4x bracket.svg", Some(4)),
            ("bracket 4pcs.dxf", Some(4)),
            ("bracket - 12 off.dxf", Some(12)),
            ("bracket qty 3.dxf", Some(3)),
            ("3mm_plate_QTY10.dxf", Some(10)),
            ("bracket (4).dxf", None),
            ("frame 2x4.dxf", None),
            ("frame 2 x4.dxf", None),
            ("bracket-4.dxf", None),
            ("x4 bracket x2.dxf", None),
            ("box.dxf", None),
            ("4x plates/bracket.dxf", None),
            ("4x plates/bracket x2.dxf", Some(2)),
            ("4x plates/x3", Some(3)),
        ] {
            assert_eq!(quantity_in_name(name), quantity, "{name}");
        }
        // An import mentions it, and changes nothing.
        let drawing = r#"<svg xmlns="http://www.w3.org/2000/svg" width="9mm" height="9mm" viewBox="0 0 9 9"><rect width="9" height="9"/></svg>"#;
        let files = ["bracket_x4.svg", "box.svg"].map(|name| (name.to_owned(), drawing.to_owned()));
        let library = Library::import(&files, &ImportOptions::default()).unwrap();
        let mentioned: Vec<_> = (library.imports.iter())
            .map(|i| i.quantity_in_name)
            .collect();
        assert_eq!(mentioned, [Some(4), None]);
        assert!(library.listed.is_empty());
    }

    #[test]
    fn numbers_and_lengths_are_read_as_people_write_them() {
        for (text, comma, value) in [
            ("12.5", false, Some(12.5)),
            ("12,5", true, Some(12.5)),
            ("1,220", false, Some(1220.0)),
            ("1.220", true, Some(1220.0)),
            ("1 220,5", true, Some(1220.5)),
            ("1,220.25", false, Some(1220.25)),
            ("1,234,567", false, Some(1_234_567.0)),
            ("0,125", false, Some(0.125)),
            ("23 1/2", false, Some(23.5)),
            ("23-1/2", false, Some(23.5)),
            ("½", false, Some(0.5)),
            ("3/0", false, None),
            ("-5", false, None),
            ("12 5", false, None),
            ("abc", false, None),
            ("", false, None),
        ] {
            assert_eq!(number(text, comma), value, "{text}");
        }
        assert_eq!(length("23 1/2\"", false), Some((23.5, Some(INCH))));
        assert_eq!(length("1.2 m", false), Some((1.2, Some(1000.0))));
        assert_eq!(length("600 mm.", false), Some((600.0, Some(1.0))));
        assert_eq!(
            size("24x12in", false, 1.0),
            Some((
                Shape::Rectangle([609.5999999999999, 304.79999999999995]),
                None
            ))
        );
        assert_eq!(
            size("600 × 300 × 18 mm", false, INCH),
            Some((Shape::Rectangle([600.0, 300.0]), Some(18.0)))
        );
        assert_eq!(size("50 dia", false, 1.0), Some((Shape::Disc(50.0), None)));
        assert_eq!(size("600", false, 1.0), None);
    }

    #[test]
    fn a_lightburn_project_takes_quantities_but_no_new_shapes() {
        let project = include_str!("../../tests/fixtures/roundtrip.lbrn2");
        let files = [("job.lbrn2".to_owned(), project.to_owned())];
        let mut library = Library::import(&files, &ImportOptions::default()).unwrap();
        let first = library.parts[0].id.clone();
        let parts = library.parts.len();
        let report = read(
            &mut library,
            &format!("Part,L,W,Qty\n{first},,,3\nSide,720,560,2\n"),
        );
        assert_eq!(asked(&library, &report.parts), [format!("{first} ×3")]);
        assert!(
            report.problems[0]
                .reason
                .starts_with("a LightBurn project is written with its own shapes only")
        );
        assert_eq!(library.parts.len(), parts);
    }
}
