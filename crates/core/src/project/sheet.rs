//! Stock outlines selected independently of cutting parts.
use super::{DrawingFile, FileImportReport, FileName, ImportOptions, Library};
use crate::import::{ImportEntry, ImportReport};
use anyhow::{Context, Result, ensure};
use nestbolt_validator::{Footprint, Polygon, RigidTransform, Units};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SheetOutline {
    pub id: String,
    pub source: String,
    pub width_mm: f64,
    pub height_mm: f64,
    /// Lower-left corner in the drawing's mm, Y-up frame, before normalization.
    pub origin_mm: [f64; 2],
    pub outline_mm: Vec<Polygon>,
    pub tolerance_mm: f64,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SheetImport {
    pub outlines: Vec<SheetOutline>,
    pub warnings: Vec<String>,
    pub imports: Vec<FileImportReport>,
}

/// The layers that draw a sheet: those given, or SHEET; and beside them those
/// named for what must be kept clear, such as "Defects". None without a SHEET.
pub(super) fn outline_layers(report: &ImportReport, given: Option<&[String]>) -> Vec<String> {
    let with_lines = || (report.layers.iter()).filter(|l| l.geometry_entities > 0);
    let mut layers = given.map_or_else(
        || {
            with_lines()
                .filter(|l| l.name.eq_ignore_ascii_case("SHEET"))
                .map(|l| l.name.clone())
                .collect()
        },
        <[String]>::to_vec,
    );
    if !layers.is_empty() {
        let defects = with_lines().filter(|l| crate::import::is_defect(&l.name));
        layers.extend(defects.map(|l| l.name.clone()));
    }
    layers
}

impl SheetImport {
    /// Explicit layer/colour choices win. Otherwise prefer SHEET over the
    /// normal cutting selection, so pre-arranged cutting parts are not holes
    /// in the stock. In other files every closed line counts: the outermost is
    /// the outline, and those inside it are holes and bad spots.
    pub fn read(name: &str, text: &str, options: &ImportOptions) -> Result<Self> {
        let called = FileName {
            name: name.into(),
            stem: super::drawing_names::plain_stem(name).into(),
            given_name: None,
        };
        Self::read_called(&called, text, options)
    }

    pub(super) fn read_called(
        called: &FileName,
        text: &str,
        options: &ImportOptions,
    ) -> Result<Self> {
        let name = &called.name;
        let mut options = options.clone();
        if options.layers.is_none() && options.colors.is_none() {
            let report = if name.to_ascii_lowercase().ends_with(".svg") {
                crate::import::inspect_svg(text, &options)
            } else if name.to_ascii_lowercase().ends_with(".dxf") {
                crate::import::inspect_dxf(text, &options)
            } else {
                anyhow::bail!("{name}: choose an SVG or DXF sheet outline");
            }?;
            options.layers = Some(outline_layers(&report, None)).filter(|l| !l.is_empty());
        }
        let file = DrawingFile {
            name: name.clone(),
            text: text.into(),
            stem: Some(called.stem.clone()),
            given_name: called.given_name.clone(),
            ..Default::default()
        };
        let library = Library::read(&[file], &options, false)?;
        let mut outlines = vec![];
        for (i, part) in library.parts.iter().enumerate() {
            // Part collision proxies may close self-touches outwards. Stock
            // may never gain usable material that way: validate the original
            // flattened curves instead and reject ambiguous stock geometry.
            let polygon = Polygon {
                outer: part.outer.flatten(options.tolerance)?,
                holes: part
                    .holes
                    .iter()
                    .map(|h| h.flatten(options.tolerance))
                    .collect::<Result<_>>()?,
            };
            let footprint = Footprint::new(&polygon, Units::Mm, RigidTransform::default())
                .with_context(|| format!("{name}: repair self-intersections or touching cutouts in the sheet outline; stock boundaries cannot be expanded to repair them"))?;
            let [x0, y0, x1, y1] = footprint.bounds();
            let move_ring =
                |ring: Vec<[f64; 2]>| ring.into_iter().map(|[x, y]| [x - x0, y - y0]).collect();
            let curved = std::iter::once(&part.outer).chain(&part.holes).any(|c| {
                c.segments
                    .iter()
                    .any(|s| !matches!(s, crate::curves::Segment::Line { .. }))
            });
            outlines.push(SheetOutline {
                id: format!("{}-sheet-{}", called.stem, i + 1),
                source: part.source.clone(),
                width_mm: x1 - x0,
                height_mm: y1 - y0,
                origin_mm: [x0, y0],
                outline_mm: vec![Polygon {
                    outer: move_ring(polygon.outer),
                    holes: polygon.holes.into_iter().map(move_ring).collect(),
                }],
                tolerance_mm: if curved { options.tolerance } else { 0.0 },
            });
        }
        ensure!(
            !outlines.is_empty(),
            "{name}: select a layer containing a closed sheet outline"
        );
        Ok(Self {
            outlines,
            warnings: library.warnings,
            imports: library.imports,
        })
    }

    /// Messages about closed lines in these outlines that are neither holes in
    /// them nor parts of the same drawing, whose report is `cut`.
    pub(super) fn left_out(&self, cut: &ImportReport) -> Vec<String> {
        let parts = |name: &String| {
            let mut layers = cut.layers.iter();
            layers.any(|l| l.name == *name && l.selected_entities > 0)
        };
        let entries = self.imports.iter().flat_map(|f| &f.report.entries);
        // Every message of a single file has its entry at the same position, but
        // those about undefined layers are summed up at the end.
        let entries = entries.filter(|e| !matches!(e, ImportEntry::UndefinedLayer { .. }));
        std::iter::zip(&self.warnings, entries)
            .filter(|(_, e)| match e {
                ImportEntry::LeftOutOfSheet { layers, .. } => !layers.iter().all(parts),
                _ => false,
            })
            .map(|(message, _)| message.clone())
            .collect()
    }
}
