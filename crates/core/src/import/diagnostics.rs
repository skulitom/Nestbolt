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
    /// A part left out because its outline, or one of its holes, crosses or
    /// touches itself, with the first such place in the frame of the parts.
    OutlineCrosses {
        source: ImportSource,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_mm: Option<[f64; 2]>,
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
    /// DXF only: an automatic selection found no layer name that says which
    /// lines are cut, and cut closed outlines on `layers` out of parts that are
    /// drawn on another layer. They can be engraving or pockets.
    HolesFromOtherLayers {
        layers: Vec<String>,
        holes: usize,
    },
    /// A DXF before R2007 that names no code page: a name such as `sample` was
    /// read as Windows-1252, and its letters can be the wrong ones.
    TextEncodingGuessed {
        sample: String,
    },
    UndefinedLayer {
        layer: String,
        count: usize,
    },
    UnitsMissing,
    PossibleInches,
    /// An SVG whose page is in pixels or has no size at all.
    PageSizeMissing,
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
    /// SVG elements kept with parts for SVG export, and elements that exports
    /// leave out: outside every part outline, or images linked to a file.
    Artwork {
        kept: usize,
        parts: usize,
        left_out: usize,
    },
}

// The historic display label is part of the public warning and part output.
// In particular an unnamed SVG element receives a generated label, not an ID.
#[derive(Clone, Debug)]
pub(super) struct Origin {
    pub label: String,
    pub location: ImportSource,
}

impl Origin {
    pub fn dxf(layer: &str, entity: &str) -> Self {
        Self {
            label: format!("{layer}:{entity}"),
            location: ImportSource::new(layer, entity, None),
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
}
