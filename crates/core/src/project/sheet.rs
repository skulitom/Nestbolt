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

/// A closed line of the drawing, with what is inside it.
struct Drawn {
    id: String,
    source: String,
    outline: Vec<Polygon>,
    footprint: Footprint,
    /// Without its holes.
    whole: Footprint,
    curved: bool,
}

fn filled(ring: &[[f64; 2]]) -> Result<Footprint> {
    let polygon = Polygon {
        outer: ring.to_vec(),
        holes: vec![],
    };
    Footprint::new(&polygon, Units::Mm, RigidTransform::default())
}

/// What the holes of an outline leave of the `whole` of it.
struct Left {
    outline: Vec<Polygon>,
    footprint: Footprint,
    /// How many of the holes run over its edge.
    over: usize,
    /// Lines that begin inside it but lie beside it: no holes of this one.
    beside: Vec<Footprint>,
}

/// Holes may run over the edge and into each other: only what no line surrounds is
/// usable.
fn without_holes(polygon: Polygon, whole: &Footprint) -> Result<Left> {
    let refused = match Footprint::new(&polygon, Units::Mm, RigidTransform::default()) {
        Ok(footprint) => {
            return Ok(Left {
                outline: vec![polygon],
                footprint,
                over: 0,
                beside: vec![],
            });
        }
        Err(refused) => refused,
    };
    let mut left = whole.clone();
    let (mut over, mut beside) = (0, vec![]);
    for ring in polygon.holes {
        let Ok(hole) = filled(&ring) else {
            return Err(refused);
        };
        let outside = hole.inside(whole, 0.0)?.outside_area;
        if outside > 0.5 * hole.area() {
            beside.push(hole);
            continue;
        }
        over += usize::from(outside > 0.0);
        left = left.subtract(&hole)?.context("its bad spots cover it")?;
    }
    Ok(Left {
        outline: left.polygons()?,
        footprint: left,
        over,
        beside,
    })
}

/// The sheets among these lines. A smaller one that runs over the edge of a sheet
/// marks a bad spot there, such as a tear: what it covers is cut off the sheet. One
/// inside a bad spot belongs to that. Also tells how many ran over an edge.
fn without_marks(drawn: Vec<Drawn>) -> Result<(Vec<Drawn>, usize)> {
    if drawn.len() < 2 {
        return Ok((drawn, 0));
    }
    let mut by_size: Vec<_> = drawn.into_iter().enumerate().collect();
    by_size.sort_by(|(_, a), (_, b)| b.whole.area().total_cmp(&a.whole.area()));
    let mut sheets: Vec<(usize, Drawn)> = vec![];
    let mut over_the_edge = 0;
    for (i, mark) in by_size {
        let area = mark.whole.area();
        let mut of = None;
        for (k, (_, sheet)) in sheets.iter().enumerate() {
            let shared = (sheet.whole.intersection(&mark.whole)?).map_or(0.0, |s| s.area());
            // Two sheets that touch or were drawn a little into each other stay two.
            if area < 0.5 * sheet.whole.area() && shared > 0.01 * area {
                of = Some((k, shared < 0.999 * area));
                break;
            }
        }
        let Some((k, over)) = of else {
            sheets.push((i, mark));
            continue;
        };
        let sheet = &mut sheets[k].1;
        over_the_edge += usize::from(over);
        if sheet.footprint.intersection(&mark.whole)?.is_none() {
            continue;
        }
        sheet.footprint = (sheet.footprint.subtract(&mark.whole)?)
            .context("the marks in this drawing cover the whole sheet")?;
        sheet.outline = sheet.footprint.polygons()?;
        sheet.curved |= mark.curved;
    }
    sheets.sort_by_key(|(i, _)| *i);
    Ok((sheets.into_iter().map(|(_, s)| s).collect(), over_the_edge))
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
        let mut drawn = vec![];
        let (mut over_the_edge, mut more) = (0, library.parts.len());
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
            let whole = filled(&polygon.outer);
            let (whole, left) = whole
                .and_then(|whole| {
                    let left = without_holes(polygon, &whole)?;
                    Ok((whole, left))
                })
                .with_context(|| format!("{name}: repair self-intersections or touching cutouts in the sheet outline; stock boundaries cannot be expanded to repair them"))?;
            over_the_edge += left.over;
            let curved = std::iter::once(&part.outer).chain(&part.holes).any(|c| {
                c.segments
                    .iter()
                    .any(|s| !matches!(s, crate::curves::Segment::Line { .. }))
            });
            let mut add = |number: usize, whole, outline, footprint| {
                drawn.push(Drawn {
                    id: format!("{}-sheet-{number}", called.stem),
                    source: part.source.clone(),
                    whole,
                    outline,
                    footprint,
                    curved,
                });
            };
            add(i + 1, whole, left.outline, left.footprint);
            for footprint in left.beside {
                more += 1;
                add(more, footprint.clone(), footprint.polygons()?, footprint);
            }
        }
        let (drawn, over) = without_marks(drawn)?;
        over_the_edge += over;
        let outlines: Vec<_> = drawn
            .into_iter()
            .map(|sheet| {
                let [x0, y0, x1, y1] = sheet.footprint.bounds();
                let move_ring =
                    |ring: Vec<[f64; 2]>| ring.into_iter().map(|[x, y]| [x - x0, y - y0]).collect();
                let moved = sheet.outline.into_iter().map(|polygon| Polygon {
                    outer: move_ring(polygon.outer),
                    holes: polygon.holes.into_iter().map(move_ring).collect(),
                });
                SheetOutline {
                    id: sheet.id,
                    source: sheet.source,
                    width_mm: x1 - x0,
                    height_mm: y1 - y0,
                    origin_mm: [x0, y0],
                    outline_mm: moved.collect(),
                    tolerance_mm: if sheet.curved { options.tolerance } else { 0.0 },
                }
            })
            .collect();
        ensure!(
            !outlines.is_empty(),
            "{name}: select a layer containing a closed sheet outline"
        );
        let mut warnings = library.warnings;
        if over_the_edge > 0 {
            warnings.push(format!(
                "{name}: {} over the edge of the sheet outline, and what {} is not used",
                if over_the_edge == 1 {
                    "a bad spot runs".into()
                } else {
                    format!("{over_the_edge} bad spots run")
                },
                if over_the_edge == 1 {
                    "it covers"
                } else {
                    "they cover"
                },
            ));
        }
        Ok(Self {
            outlines,
            warnings,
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
