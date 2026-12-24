//! Labels: the number or the name of its part in single-line strokes on every
//! piece, so that nobody has to guess which is which after cutting.
use std::collections::HashMap;

use nestbolt_validator::job::Layout;

use super::*;
use crate::curves::Affine;
use crate::export::DrawnLayer;
use crate::import::{engraving, lettering};
use crate::label::{Ground, Spot, Strokes, Text, directions, spot};

/// What labels say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LabelText {
    /// The part's place in the request's list, as on the job sheet.
    #[default]
    Number,
    /// The part's name. A piece without room for it gets the number.
    Name,
}

/// Text on every piece, in single lines for a pen, an engraving pass or a V-bit.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Labels {
    #[serde(default)]
    pub text: LabelText,
    /// Height of the capitals, 1 to 100 mm. A label shrinks to fit its part, down
    /// to 2 mm; a part with no room for that gets none.
    #[serde(default = "default_height")]
    pub height_mm: f64,
}

fn default_height() -> f64 {
    5.0
}

/// The room around a label, per height of its capitals.
const AIR: f64 = 0.35;

/// Smaller letters burn or cut into each other, and nobody reads them at arm's
/// length.
const LEAST_HEIGHT_MM: f64 = 2.0;

impl Default for Labels {
    fn default() -> Self {
        Self {
            text: LabelText::default(),
            height_mm: default_height(),
        }
    }
}

/// The label of a part, in the part's own frame (mm, Y up).
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct PartLabel {
    pub id: String,
    /// What it says.
    pub text: String,
    /// Height of its capitals.
    pub height_mm: f64,
    /// The middle of the text.
    pub center_mm: [f64; 2],
    /// The direction it is written in, counter-clockwise.
    pub angle_degrees: f64,
    /// Its strokes as SVG path data: open lines, without a fill.
    pub path: String,
    /// The same for a copy that is placed as its mirror image: reversed, so that it
    /// reads the right way round there.
    pub mirrored_path: String,
    /// The strokes for both.
    #[serde(skip)]
    strokes: [Vec<Contour>; 2],
}

/// The labels of a request's parts, and the layer that SVG and DXF files have
/// them on.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct PartLabels {
    pub layer: String,
    /// The layer's colour, `#rrggbb`: unlike those of the cuts and engravings.
    pub color: String,
    #[serde(skip)]
    aci: u8,
    pub labels: Vec<PartLabel>,
    /// Parts with their number instead: there is no room for the name, or the
    /// alphabet lacks its letters.
    pub numbered: Vec<PartName>,
    /// Parts with no room for a label.
    pub without: Vec<PartName>,
    /// The last two in words; empty if every part has the label that was asked for.
    pub note: String,
}

/// What a layout's files have as labels.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct LabelReport {
    pub layer: String,
    /// The layer's colour, `#rrggbb`.
    pub color: String,
    /// Pieces with a label.
    pub copies: u32,
    /// Parts with their number instead of their name: there is no room for the
    /// name, or the alphabet lacks its letters.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub numbered: Vec<PartName>,
    /// Parts with no room for a label.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub without: Vec<PartName>,
}

/// A name in the letters that there are; None if too little of it would be left to
/// know it by.
fn writable(name: &str) -> Option<String> {
    let letters = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).count();
    let kept: String = name.chars().filter(|c| lettering::has(*c)).collect();
    let kept = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    (kept == name
        || 3 * letters(&kept) > 2 * letters(name) && kept.chars().any(char::is_alphabetic))
    .then_some(kept)
}

/// Whether a number reads as another one of `count` when it lies upside down.
fn turns_into_another(number: u32, count: usize) -> bool {
    let turned: Option<String> = (number.to_string().chars().rev())
        .map(|c| match c {
            '0' | '1' | '8' => Some(c),
            '6' => Some('9'),
            '9' => Some('6'),
            _ => None,
        })
        .collect();
    turned
        .filter(|t| !t.starts_with('0'))
        .and_then(|t| t.parse::<u32>().ok())
        .is_some_and(|t| t != number && t as usize <= count)
}

/// The material of a part, and what is engraved on it.
fn ground(part: &LibraryPart) -> Ground {
    let mut ground = Ground::default();
    for polygon in part.geometry() {
        ground.rings.push(polygon.outer.clone());
        ground.rings.extend(polygon.holes.iter().cloned());
    }
    for element in part.artwork.iter().flat_map(|a| &a.elements) {
        let cover = engraving::cover(element);
        ground.solids.extend(cover.solids);
        ground.lines.extend(cover.lines);
    }
    ground
}

fn path_data(strokes: &[Contour]) -> String {
    let mut d = String::new();
    for stroke in strokes {
        crate::export::svg_path(stroke, &mut d, false);
    }
    d.trim_end().to_owned()
}

impl PartLabel {
    fn new(id: &str, text: String, strokes: &Strokes, spot: &Spot) -> Self {
        let strokes = [false, true].map(|mirrored| strokes.at(spot, mirrored));
        Self {
            id: id.to_owned(),
            text,
            height_mm: spot.height,
            center_mm: spot.center,
            angle_degrees: spot.angle.to_degrees(),
            path: path_data(&strokes[0]),
            mirrored_path: path_data(&strokes[1]),
            strokes,
        }
    }
}

impl Request {
    /// Ask for labels, or for others than there are: `number` or `name`, or `none` to
    /// leave them out. A height alone changes the labels that there are, or asks for
    /// numbers of that height.
    pub fn set_labels(&mut self, text: Option<&str>, height_mm: Option<f64>) -> Result<()> {
        let text = match text {
            Some("none") => {
                ensure!(
                    height_mm.is_none(),
                    "leave out the height of labels that are left out"
                );
                self.labels = None;
                return Ok(());
            }
            Some("number") => Some(LabelText::Number),
            Some("name") => Some(LabelText::Name),
            Some(other) => {
                anyhow::bail!("labels can be \"number\", \"name\" or \"none\", not {other:?}")
            }
            None => None,
        };
        if text.is_some() || height_mm.is_some() {
            let labels = self.labels.get_or_insert_default();
            labels.text = text.unwrap_or(labels.text);
            labels.height_mm = height_mm.unwrap_or(labels.height_mm);
        }
        Ok(())
    }
}

impl Library {
    /// The labels that `request` asks for, each found once per part. None without
    /// `labels`, or for a LightBurn project, which is exported as it was drawn.
    pub fn labels(&self, request: &Request) -> Result<Option<PartLabels>> {
        let Some(options) = request.labels else {
            return Ok(None);
        };
        ensure!(
            (1.0..=100.0).contains(&options.height_mm),
            "labels can be 1 to 100 mm high, not {} mm",
            options.height_mm
        );
        if self.lightburn.is_some() {
            return Ok(None);
        }
        let least = LEAST_HEIGHT_MM.min(options.height_mm);
        let (color, aci) =
            engraving::label_color(self.parts.iter().filter_map(|p| p.artwork.as_ref()));
        let mut found = PartLabels {
            layer: engraving::LABEL.to_owned(),
            color: color.to_owned(),
            aci,
            labels: vec![],
            numbered: vec![],
            without: vec![],
            note: String::new(),
        };
        let by_id: HashMap<&str, &LibraryPart> =
            self.parts.iter().map(|p| (p.id.as_str(), p)).collect();
        let names = self.names(request);
        for name in &names {
            let Some(part) = by_id.get(name.id.as_str()) else {
                continue;
            };
            let ground = ground(part);
            let directions = directions(&ground.rings);
            let label = |text: String, underlined: bool| {
                let strokes = Strokes::new(&text, underlined).ok()?;
                let wanted = Text {
                    size: strokes.size,
                    air: AIR,
                    height: options.height_mm,
                    least,
                };
                let spot = spot(&ground, &directions, &wanted)?;
                Some(PartLabel::new(&name.id, text, &strokes, &spot))
            };
            let named = (options.text == LabelText::Name)
                .then(|| writable(&name.name).and_then(|text| label(text, false)));
            let numbered = matches!(named, Some(None));
            let number = || {
                let turns = turns_into_another(name.number, names.len());
                label(name.number.to_string(), turns)
            };
            match named.flatten().or_else(number) {
                Some(label) => {
                    found.labels.push(label);
                    if numbered {
                        found.numbered.push(name.clone());
                    }
                }
                None => found.without.push(name.clone()),
            }
        }
        found.note = exceptions(&found.numbered, &found.without)
            .trim()
            .to_owned();
        Ok(Some(found))
    }

    /// The labels in a layout's files. Sheets of `request` that are already cut have
    /// no files.
    pub fn label_report(&self, request: &Request, layout: &Layout) -> Result<Option<LabelReport>> {
        let Some(found) = self.labels(request)? else {
            return Ok(None);
        };
        let mut copies = HashMap::<&str, u32>::new();
        let cut = |id: &String| request.cut_sheets.contains(id);
        for p in layout.placements.iter().filter(|p| !cut(&p.sheet_id)) {
            *copies.entry(p.part_id.as_str()).or_default() += 1;
        }
        let placed = |names: &[PartName]| -> Vec<PartName> {
            let on_a_sheet = names.iter().filter(|n| copies.contains_key(n.id.as_str()));
            on_a_sheet.cloned().collect()
        };
        Ok(Some(LabelReport {
            layer: found.layer.clone(),
            color: found.color.clone(),
            copies: (found.labels.iter())
                .filter_map(|l| copies.get(l.id.as_str()))
                .sum(),
            numbered: placed(&found.numbered),
            without: placed(&found.without),
        }))
    }
}

impl PartLabels {
    /// The labels of the copies on a sheet, for its files.
    pub(super) fn on_sheet(&self, layout: &Layout, sheet_id: &str) -> DrawnLayer {
        let by_id: HashMap<&str, &PartLabel> =
            self.labels.iter().map(|l| (l.id.as_str(), l)).collect();
        let scale = Affine::scale(layout.units.to_mm());
        let paths = (layout.placements.iter())
            .filter(|p| p.sheet_id == sheet_id)
            .filter_map(|p| {
                let label = by_id.get(p.part_id.as_str())?;
                let place = Affine::placement(&p.transform).then(scale);
                let strokes = &label.strokes[usize::from(p.transform.mirrored)];
                Some((
                    format!("{}#{}-label", p.part_id, p.copy_index),
                    strokes.iter().map(|c| c.transformed(&place)).collect(),
                ))
            })
            .collect();
        DrawnLayer {
            name: self.layer.clone(),
            color: (
                u32::from_str_radix(&self.color[1..], 16).expect("a palette colour"),
                self.aci,
            ),
            paths,
        }
    }
}

/// The first of these parts, and how many more there are, for a sentence.
pub(super) fn some_parts(parts: impl Iterator<Item = String>) -> String {
    let parts: Vec<_> = parts.collect();
    let (shown, rest) = parts.split_at(parts.len().min(8));
    let more = match rest.len() {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    format!("{}{more}", shown.join(", "))
}

/// The parts with another label than was asked for, and those with none, in words.
fn exceptions(numbered: &[PartName], without: &[PartName]) -> String {
    let mut out = String::new();
    if !numbered.is_empty() {
        out.push_str(&format!(
            " These have their number as a label, since their name does not fit or has letters that labels lack: {}.",
            some_parts(numbered.iter().map(PartName::in_words))
        ));
    }
    if !without.is_empty() {
        out.push_str(&format!(
            " No room for a label: {}.",
            some_parts(without.iter().map(PartName::in_words))
        ));
    }
    out
}

impl LabelReport {
    /// The report in words, for a summary.
    pub fn note(&self) -> String {
        let mut out = String::new();
        if self.copies > 0 {
            out = format!(
                " {} on layer {} ({}): set it to engrave or draw, not to cut.",
                if self.copies == 1 {
                    "1 piece has a label".into()
                } else {
                    format!("{} pieces have a label", self.copies)
                },
                self.layer,
                self.color
            );
        }
        out + &exceptions(&self.numbered, &self.without)
    }
}

/// `label_report` in words, for a summary. A LightBurn project has no labels, and
/// who asked for them has to know.
pub(super) fn labels_note(
    library: &Library,
    request: &Request,
    report: Option<&LabelReport>,
) -> String {
    match report {
        Some(report) => report.note(),
        None if request.labels.is_some() && library.lightburn.is_some() => {
            " There are no labels in the files: a LightBurn project is exported as it was drawn."
                .into()
        }
        None => String::new(),
    }
}

/// What tells the pieces of a layout apart, for its summary: the job sheet, and the
/// labels if `request` asks for them. Empty if it has no pieces.
pub fn papers_note(
    library: &Library,
    request: &Request,
    layout: &Layout,
    labels: Option<&LabelReport>,
) -> String {
    if layout.placements.is_empty() {
        return String::new();
    }
    format!(
        " Print job-sheet.html to see which piece is which.{}",
        labels_note(library, request, labels)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_keeps_the_letters_that_there_are_or_is_lost() {
        assert_eq!(writable("Tür links").unwrap(), "Tür links");
        assert_eq!(writable("Side ™ 2").unwrap(), "Side 2");
        // What is left of these would name another part, or none.
        assert_eq!(writable("Рама 2"), None);
        assert_eq!(writable("底板 A"), None);
        assert_eq!(writable("4711").unwrap(), "4711");
    }

    #[test]
    fn a_number_that_turns_into_another_is_known() {
        let turns = |count| -> Vec<u32> {
            (1..=count as u32)
                .filter(|&n| turns_into_another(n, count))
                .collect()
        };
        assert!(turns(8).is_empty());
        assert_eq!(turns(20), [6, 9]);
        assert_eq!(
            turns(99),
            [6, 9, 16, 18, 19, 61, 66, 68, 81, 86, 89, 91, 98, 99]
        );
    }
}
