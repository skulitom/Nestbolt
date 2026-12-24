use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Drawing entity associated with an import diagnostic. Layer names are resolved
/// through block and group inheritance. SVG IDs are present when available.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ImportSource {
    pub layer: String,
    pub entity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

impl ImportSource {
    pub(super) fn new(layer: &str, entity: &str, id: Option<&str>) -> Self {
        Self {
            layer: layer.into(),
            entity: entity.into(),
            id: id.map(str::to_owned),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SkipReason {
    Unsupported,
    RationalSpline,
    InvalidSpline,
    Hidden,
    NotCutGeometry,
    PaperSpace,
    NoStrokeOrFill,
    IgnoredLayer,
    /// An SVG shape painted only by its fill in a drawing with stroked
    /// outlines: engraving artwork, not a cut outline.
    FillOnly,
}

/// Structured counterpart to one entry in the ordered warning list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum ImportEntry {
    Skipped {
        source: ImportSource,
        reason: SkipReason,
        count: usize,
    },
    NotSelected {
        layer: String,
        color: String,
        count: usize,
    },
    /// Cut layers were chosen by their names, but closed outlines on `layers`
    /// lie outside the parts of `cut_layers` or go round them, so these layers
    /// are cut too. `outlines` counts those outlines, not the holes in them.
    OutlinesTaken {
        cut_layers: Vec<String>,
        layers: Vec<String>,
        outlines: usize,
    },
    /// Closed lines on `layers` lie inside a sheet outline whose own layers were
    /// chosen, so they are no holes or bad spots in it.
    LeftOutOfSheet {
        layers: Vec<String>,
        lines: usize,
    },
    /// A rectangle on `layer` goes round finished parts, as the border of a page
    /// does. The layer, with this many closed outlines, is left out.
    BorderLeftOut {
        layer: String,
        outlines: usize,
    },
    UnknownBlock {
        source: ImportSource,
        block: String,
    },
    UnresolvedUse {
        source: ImportSource,
        href: String,
    },
    FitPointSpline {
        source: ImportSource,
    },
    /// A rational SPLINE with spans that have no exact arc or Bézier (hyperbolic,
    /// rational cubic or nearly parabolic), imported as cubic Béziers within
    /// `within_mm` of the curve.
    RationalSplineApproximated {
        source: ImportSource,
        within_mm: f64,
    },
    PolylineWidth {
        source: ImportSource,
    },
    OutlineTouches {
        source: ImportSource,
        closed_under_mm: f64,
    },
    OutlineCrosses {
        source: ImportSource,
    },
    /// A part left out because its outline and holes have more `points` than can
    /// be checked.
    TooManyPoints {
        source: ImportSource,
        points: usize,
    },
    DegenerateContour {
        source: ImportSource,
    },
    OverlapsKept {
        sources: Vec<ImportSource>,
    },
    Cleanup,
    GapClosed {
        gap: usize,
    },
    OpenContour {
        contour: usize,
    },
    DuplicateHandle {
        handle: String,
        count: usize,
    },
    UndefinedLayer {
        layer: String,
        count: usize,
    },
    /// The file lacks the ending that every DXF should have. If its list of
    /// shapes has no end either, it may have lost some, as a broken download has.
    EndMissing {
        shapes_complete: bool,
    },
    UnitsMissing,
    PossibleInches,
    /// An SVG whose page is in pixels or has no size at all.
    PageSizeMissing,
    /// Everything in the drawing is `factor` times the size that it was read at,
    /// as `scale` asks.
    Scaled {
        factor: f64,
    },
    SvgSliceNotClipped,
    /// Open SVG paths of the selected colours lying on a part: kept as
    /// artwork that moves with the part, not as cut outlines or holes.
    OpenArtwork {
        sources: Vec<ImportSource>,
    },
    /// Engraved text kept as text, since the single-line alphabet lacks
    /// `character`. Laser software without a font for it can leave it out.
    TextKept {
        layer: String,
        character: String,
        count: usize,
    },
    /// SVG text kept as text on its part: in SVG exports only, and laser
    /// software can leave it out of those.
    SvgText {
        count: usize,
    },
    /// `parts` come out as thin rings, `narrowest_mm` to `widest_mm` wide: a closed
    /// line follows the edge of each all round, a little inside it. If
    /// `drawn_twice`, it is so close that the outline was probably drawn or traced
    /// twice; otherwise it may be a line to stitch, fold or engrave.
    /// `Options::solid_parts` makes such a part solid.
    ThinRings {
        parts: Vec<String>,
        drawn_twice: bool,
        narrowest_mm: f64,
        widest_mm: f64,
    },
    /// Two parts with nearly the same outline lie on top of each other, at most
    /// `apart_mm` from line to line, as when a shape is pasted twice.
    SameOutline {
        pairs: Vec<[String; 2]>,
        apart_mm: f64,
    },
    /// Closed lines that lie exactly on another one, drawn in other pieces, such as a
    /// circle and two arcs. They are left out.
    RepeatedOutlines {
        sources: Vec<ImportSource>,
    },
    /// The first part of each pair fills a hole of the second, at most `apart_mm`
    /// from line to line: that hole drawn twice, or an inlay.
    FillsHole {
        pairs: Vec<[String; 2]>,
        apart_mm: f64,
    },
    /// Holes of `parts` are drawn twice, at most `apart_mm` from line to line, so that
    /// both lines are cut.
    HolesTwice {
        parts: Vec<String>,
        apart_mm: f64,
    },
    /// What `Options::solid_parts` did: of the closed lines inside `parts`,
    /// `left_out` were their edge drawn again, and `marks` are engraved now.
    /// `absorbed` lay in such a line and are parts no more, but holes or marks;
    /// `unchanged` had no line inside.
    MadeSolid {
        parts: Vec<String>,
        left_out: usize,
        marks: usize,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        absorbed: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        unchanged: Vec<String>,
    },
    /// The outline of a sheet is drawn twice, and its inner line left out.
    SheetEdgeTwice {
        apart_mm: f64,
    },
    /// SVG elements kept with parts for SVG export, and elements that exports
    /// leave out: outside every part outline, or images linked to a file.
    Artwork {
        kept: usize,
        parts: usize,
        left_out: usize,
    },
}

/// The first few ids of a list, in words.
fn ids(parts: &[String]) -> String {
    let shown: Vec<_> = parts.iter().take(6).map(|p| format!("{p:?}")).collect();
    match (parts.len().saturating_sub(6), &shown[..]) {
        (0, [one]) => one.clone(),
        (0, [first @ .., last]) => format!("{} and {last}", first.join(", ")),
        (more, _) => format!("{} and {more} more", shown.join(", ")),
    }
}

/// `1 hole`, `2 holes`.
pub(super) fn counted(count: usize, thing: &str) -> String {
    format!("{count} {thing}{}", if count == 1 { "" } else { "s" })
}

/// A distance in mm, or two if they differ.
fn millimetres(from: f64, to: f64) -> String {
    let shown = [from, to].map(|mm| format!("{mm:.1}"));
    match [&*shown[0], &*shown[1]] {
        [_, "0.0"] => "less than 0.1 mm".into(),
        ["0.0", to] => format!("up to {to} mm"),
        [from, to] if from == to => format!("{to} mm"),
        [from, to] => format!("{from} to {to} mm"),
    }
}

/// How far apart two lines are where they are furthest, in words.
fn at_most(mm: f64) -> String {
    match millimetres(mm, mm) {
        less if less.starts_with("less") => less,
        most => format!("at most {most}"),
    }
}

impl ImportEntry {
    /// The ids of the parts it names, which a library gives in place of `part-<n>`.
    #[cfg(feature = "search")]
    pub(crate) fn parts_mut(&mut self) -> Vec<&mut String> {
        match self {
            Self::ThinRings { parts, .. } | Self::HolesTwice { parts, .. } => {
                parts.iter_mut().collect()
            }
            Self::SameOutline { pairs, .. } | Self::FillsHole { pairs, .. } => {
                pairs.iter_mut().flatten().collect()
            }
            Self::MadeSolid {
                parts,
                absorbed,
                unchanged,
                ..
            } => [parts, absorbed, unchanged].into_iter().flatten().collect(),
            _ => vec![],
        }
    }

    /// The message of an entry about parts, whatever their ids are by then.
    pub(crate) fn words(&self) -> Option<String> {
        Some(match self {
            Self::ThinRings {
                parts,
                drawn_twice,
                narrowest_mm,
                widest_mm,
            } => {
                let (is, its, them) = if parts.len() == 1 {
                    (
                        "is a ring",
                        "its outline",
                        "it is one solid piece, make it solid",
                    )
                } else {
                    (
                        "are rings",
                        "the outline of each",
                        "they are solid pieces, make them solid",
                    )
                };
                let width = millimetres(*narrowest_mm, *widest_mm);
                if *drawn_twice {
                    let only = match width.starts_with("less") {
                        true => "",
                        false => "only ",
                    };
                    format!(
                        "{} {is} {only}{width} wide: a second line runs beside {its} all round, as when a shape is drawn or traced twice. Both lines are cut, and other parts can be nested inside. If {them}",
                        ids(parts)
                    )
                } else {
                    format!(
                        "{} {is} {width} wide: a closed line runs inside {its} all round, and is cut. If it is a line to stitch, fold or engrave, make {} solid: then it is engraved",
                        ids(parts),
                        if parts.len() == 1 {
                            "the part"
                        } else {
                            "the parts"
                        }
                    )
                }
            }
            Self::SameOutline { pairs, apart_mm } => {
                let (first, second) = (&pairs[0][0], &pairs[0][1]);
                let more = match pairs.len() - 1 {
                    0 => String::new(),
                    1 => ", and so do 2 other parts".into(),
                    n => format!(", and so do {n} other pairs"),
                };
                let apart = at_most(*apart_mm);
                format!(
                    "{first:?} and {second:?} lie on top of each other and have the same outline, {apart} apart, as when a shape is pasted twice{more}. If one of them is enough, set the quantity of the other to 0, or delete it in the drawing"
                )
            }
            Self::RepeatedOutlines { sources } => match sources.len() {
                1 => "1 closed line is drawn twice in the same place: it counts once".into(),
                n => format!(
                    "{n} closed lines are drawn twice, each in the same place: they count once"
                ),
            },
            Self::FillsHole { pairs, apart_mm } => {
                let apart = millimetres(*apart_mm, *apart_mm);
                match &pairs[..] {
                    [[part, around]] => format!(
                        "{part:?} fills a hole of {around:?}, {apart} from its edge at most, as when a hole is drawn twice. If it is no part of its own, set its quantity to 0, or delete it in the drawing"
                    ),
                    _ => format!(
                        "{} fill holes of other parts, {apart} from their edge at most, as when holes are drawn twice. If they are no parts of their own, set their quantities to 0, or delete them in the drawing",
                        ids(&pairs.iter().map(|p| p[0].clone()).collect::<Vec<_>>())
                    ),
                }
            }
            Self::HolesTwice { parts, apart_mm } => {
                let apart = at_most(*apart_mm);
                match &parts[..] {
                    [part] => format!(
                        "a hole of {part:?} is drawn twice, {apart} apart, and both lines are cut. Delete one of them in the drawing"
                    ),
                    _ => format!(
                        "holes of {} are drawn twice, {apart} apart, and both lines are cut. Delete one of each two in the drawing",
                        ids(parts)
                    ),
                }
            }
            Self::MadeSolid {
                parts,
                left_out,
                marks,
                absorbed,
                unchanged,
            } => {
                let mut said = vec![];
                let are = |n: usize| if n == 1 { "is" } else { "are" };
                if !parts.is_empty() {
                    let mut what = vec![];
                    if *left_out > 0 {
                        what.push(match left_out {
                            1 => "1 line drawn twice is left out".to_owned(),
                            n => format!("{n} lines drawn twice are left out"),
                        });
                    }
                    if *marks > 0 {
                        what.push(match marks {
                            1 => "1 inner line is engraved, not cut".to_owned(),
                            n => format!("{n} inner lines are engraved, not cut"),
                        });
                    }
                    said.push(format!(
                        "{} {} solid, as asked: {}",
                        ids(parts),
                        are(parts.len()),
                        what.join(", and ")
                    ));
                }
                if !absorbed.is_empty() {
                    said.push(format!(
                        "{} {} no part of {} own any more, but a hole or a mark in it",
                        ids(absorbed),
                        are(absorbed.len()),
                        if absorbed.len() == 1 { "its" } else { "their" }
                    ));
                }
                if !unchanged.is_empty() {
                    said.push(format!(
                        "{} {} solid already",
                        ids(unchanged),
                        if unchanged.len() == 1 { "was" } else { "were" }
                    ));
                }
                said.join(". ")
            }
            Self::SheetEdgeTwice { apart_mm } => format!(
                "the outline of the sheet is drawn twice, {} apart: the inner line is left out",
                millimetres(*apart_mm, *apart_mm)
            ),
            _ => return None,
        })
    }
}

// The historic display label is part of the public warning and part output.
// In particular an unnamed SVG element receives a generated label, not an ID.
#[derive(Clone, Debug)]
pub(super) struct Origin {
    pub label: String,
    pub location: ImportSource,
    /// The named element, group or block that it is in.
    pub scope: super::naming::Scope,
    /// How the entity is drawn, by its position among the looks of the drawing.
    pub look: usize,
}

impl Origin {
    pub fn dxf(layer: &str, entity: &str) -> Self {
        Self {
            label: format!("{layer}:{entity}"),
            location: ImportSource::new(layer, entity, None),
            scope: None,
            look: 0,
        }
    }
}
impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

#[derive(Default)]
pub(super) struct Diagnostics {
    pub messages: Vec<String>,
    pub entries: Vec<ImportEntry>,
}

impl Diagnostics {
    pub fn push(&mut self, entry: ImportEntry, message: String) {
        self.messages.push(message);
        self.entries.push(entry);
    }

    /// An entry that has the words for its own message.
    pub fn say(&mut self, entry: ImportEntry) {
        let message = entry.words().unwrap_or_default();
        self.push(entry, message);
    }

    /// Put others before these, but after one about the file's own end.
    pub fn precede(&mut self, first: Self) {
        let at = usize::from(matches!(
            self.entries.first(),
            Some(ImportEntry::EndMissing { .. })
        ));
        self.messages.splice(at..at, first.messages);
        self.entries.splice(at..at, first.entries);
    }
}
