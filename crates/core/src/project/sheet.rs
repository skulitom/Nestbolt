//! Stock outlines selected independently of cutting parts.
use super::{FileImportReport, ImportOptions, Library};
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

impl SheetOutline {
    /// A part's drawn outline as a sheet, its holes included.
    pub(super) fn of_part(part: &super::LibraryPart, id: String, tolerance: f64) -> Result<Self> {
        // Part collision proxies may close self-touches outwards. Stock may never
        // gain usable material that way: validate the original flattened curves
        // instead and reject ambiguous stock geometry.
        let polygon = Polygon {
            outer: part.outer.flatten(tolerance)?,
            holes: part
                .holes
                .iter()
                .map(|h| h.flatten(tolerance))
                .collect::<Result<_>>()?,
        };
        let footprint = Footprint::new(&polygon, Units::Mm, RigidTransform::default())
            .context("repair self-intersections or touching cutouts in the sheet outline; stock boundaries cannot be expanded to repair them")?;
        let [x0, y0, x1, y1] = footprint.bounds();
        let move_ring =
            |ring: Vec<[f64; 2]>| ring.into_iter().map(|[x, y]| [x - x0, y - y0]).collect();
        let curved = std::iter::once(&part.outer).chain(&part.holes).any(|c| {
            c.segments
                .iter()
                .any(|s| !matches!(s, crate::curves::Segment::Line { .. }))
        });
        Ok(Self {
            id,
            source: part.source.clone(),
            width_mm: x1 - x0,
            height_mm: y1 - y0,
            origin_mm: [x0, y0],
            outline_mm: vec![Polygon {
                outer: move_ring(polygon.outer),
                holes: polygon.holes.into_iter().map(move_ring).collect(),
            }],
            tolerance_mm: if curved { tolerance } else { 0.0 },
        })
    }
}

/// A drawn sheet turned counterclockwise by whole quarter turns, its lower-left
/// corner at 0,0 again, and its width and height.
pub(super) fn turned(
    outline: &[Polygon],
    width: f64,
    height: f64,
    degrees: u16,
) -> Result<(Vec<Polygon>, f64, f64)> {
    let turn: fn([f64; 2], [f64; 2]) -> [f64; 2] = match degrees {
        0 => |p, _| p,
        90 => |[x, y], [_, h]| [h - y, x],
        180 => |[x, y], [w, h]| [w - x, h - y],
        270 => |[x, y], [w, _]| [y, w - x],
        _ => anyhow::bail!("turn_degrees must be 0, 90, 180 or 270, not {degrees}"),
    };
    let ring = |r: &Vec<[f64; 2]>| r.iter().map(|&p| turn(p, [width, height])).collect();
    let polygons = outline.iter().map(|p| Polygon {
        outer: ring(&p.outer),
        holes: p.holes.iter().map(ring).collect(),
    });
    let (width, height) = match degrees % 180 {
        0 => (width, height),
        _ => (height, width),
    };
    Ok((polygons.collect(), width, height))
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SheetImport {
    pub outlines: Vec<SheetOutline>,
    pub warnings: Vec<String>,
    pub imports: Vec<FileImportReport>,
}

impl SheetImport {
    /// Explicit layer/colour choices win. Otherwise prefer SHEET over the
    /// normal cutting selection, so pre-arranged cutting parts are not holes
    /// in the stock. Plain remnant files retain normal outline selection.
    pub fn read(name: &str, text: &str, options: &ImportOptions) -> Result<Self> {
        // Mirrored copies are of parts: a sheet is only what the drawing has.
        let mut options = ImportOptions {
            mirrored_copies: None,
            ..options.clone()
        };
        if options.layers.is_none() && options.colors.is_none() {
            let report = if name.to_ascii_lowercase().ends_with(".svg") {
                crate::import::inspect_svg(text, &options)
            } else if name.to_ascii_lowercase().ends_with(".dxf") {
                crate::import::inspect_dxf(text, &options)
            } else {
                anyhow::bail!("{name}: choose an SVG or DXF sheet outline");
            }?;
            let layers: Vec<_> = report
                .layers
                .iter()
                .filter(|l| l.name.eq_ignore_ascii_case("SHEET") && l.geometry_entities > 0)
                .map(|l| l.name.clone())
                .collect();
            if !layers.is_empty() {
                options.layers = Some(layers);
            }
        }
        let mut library = Library::read(&[(name.into(), text.into())], &options, false)?;
        for import in &mut library.imports {
            // Holes in a sheet are where no part may lie, whatever their layer.
            import.report.holes_from_other_layers = None;
            import.report.splitting_colors = vec![];
            import.report.outlines_around_parts = None;
        }
        let mut outlines = vec![];
        for (i, part) in library.parts.iter().enumerate() {
            let stem = std::path::Path::new(name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("drawing");
            let id = format!("{stem}-sheet-{}", i + 1);
            outlines.push(
                SheetOutline::of_part(part, id, options.tolerance)
                    .with_context(|| name.to_owned())?,
            );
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
}
