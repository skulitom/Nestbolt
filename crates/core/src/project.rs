//! The user-facing job description shared by the CLI, MCP server and browser:
//! a library of imported parts with exact curves, and a request naming the
//! parts, quantities, sheets and spacing. Polygon jobs for the solver and the
//! independent checker are derived from it; exports use the exact curves.
use std::collections::HashMap;

use anyhow::{Context, Result, bail, ensure};
use nestbolt_validator::{
    Units,
    job::{Job, MAX_COPIES, Margins, Mode, Part, Rotations, Stock},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::curves::Contour;
use crate::export::Outline;
use crate::import::{Import, Options as ImportOptions, import_dxf, import_stock, import_svg};

mod anchor;
mod cutting;
#[cfg(not(target_family = "wasm"))]
mod draft;
mod drawing_names;
mod failure;
mod job_sheet;
mod labels;
mod list;
mod missing;
mod names;
mod outcome;
mod roll;
mod shorthand;
mod tally;
mod warnings;
mod workbook;

pub use drawing_names::{DrawingFile, FileName, TakenNames, name_files};
pub use job_sheet::{JobSheetOptions, LengthUnit, PaperOptions};
use labels::labels_note;
pub use labels::{LabelReport, LabelText, Labels, PartLabel, PartLabels, papers_note};
pub use list::{
    Grain, ListBoard, ListOptions, ListProblem, ListRefused, ListReport, ListText, ListedPart,
    decode_list, is_list, quantity_in_name,
};
pub use missing::{Missing, MissingPart, MissingReason, NotAllPlaced, Shortage};
pub use names::PartName;
pub use outcome::outcome;
pub use roll::{CutOff, cut_off_note};
pub use shorthand::read_request;
pub use tally::PartCount;
pub use warnings::ImportWarning;
mod keep;
mod lightburn;
pub use anchor::{AnchorMove, AnchorReason, PlacementAnchor};
#[cfg(not(target_family = "wasm"))]
pub use cutting::limit_threads;
pub use cutting::{CuttingReport, PreparedRequest};
#[cfg(not(target_family = "wasm"))]
pub use draft::{Draft, Place, discard_drafts};
pub use failure::{Failed, Failure, FailureCode, read_file, write_new};
mod sheet;
pub use lightburn::{ExportFile, LightBurnProject};
pub use sheet::{SheetImport, SheetOutline};

/// Imported parts in millimetres, with the tolerance of their polygons.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Library {
    pub version: u32,
    /// Maximum distance between each exact curve and its polygon, in mm.
    pub tolerance: f64,
    pub parts: Vec<LibraryPart>,
    pub warnings: Vec<String>,
    #[serde(default)]
    pub imports: Vec<FileImportReport>,
    /// Stock outlines are separate from cutting parts and never nested as parts
    /// merely because they were discovered on a SHEET layer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sheet_outlines: Vec<SheetOutline>,
    /// Original editable project, used for preserving LightBurn exports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lightburn: Option<LightBurnProject>,
    /// What a parts list read with the drawings asks for: a request without
    /// `parts` nests these. Releases up to v0.5.0 refuse this field as unknown.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub listed: Vec<ListedPart>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct FileImportReport {
    /// The file's name, with folders or a number where other files of the library
    /// have the same one. Messages begin with it, and so do the sources of its parts.
    pub file: String,
    /// What its part ids begin with, where that is not simply the file's name
    /// without its ending. Newer than v0.5.0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stem: Option<String>,
    /// The file's own name, where `file` has a number to tell it from another.
    /// Newer than v0.5.0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given_name: Option<String>,
    pub report: crate::import::ImportReport,
    /// How many of it the file's name seems to ask for, such as 4 for
    /// `bracket_x4.dxf`. Nothing uses it unasked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantity_in_name: Option<u32>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LibraryPart {
    pub id: String,
    /// Source file and element, layer or block.
    pub source: String,
    /// What the drawing calls the part, where `source` does not say: a label, a
    /// group or a block with only this part, a text on it, or a layer of its own.
    /// Releases up to v0.5.0 refuse this field as unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub outer: Contour,
    pub holes: Vec<Contour>,
    pub polygon: nestbolt_validator::Polygon,
    /// All collision components of a rigid unit. Empty for legacy single-part
    /// libraries, whose geometry is the polygon field above.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<nestbolt_validator::Polygon>,
    pub area_mm2: f64,
    pub bounds_mm: [f64; 4],
    /// SVG imports: the colour of each cut contour and the source elements
    /// lying on the part (score lines, engraved fills, text, images), which SVG
    /// exports move with every placement. Absent for other sources and for
    /// parts with black outlines and nothing else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artwork: Option<crate::import::PartArtwork>,
}

/// Split a file's messages into those worth reading one by one and a single
/// line for all its undefined layers: small DXF writers define none of them.
fn undefined_layers(
    warnings: Vec<String>,
    entries: &[crate::import::ImportEntry],
) -> (Vec<String>, Option<String>) {
    use crate::import::ImportEntry::UndefinedLayer;
    let mut layers = vec![];
    let (mut own, mut minor) = (vec![], None);
    for (i, warning) in warnings.into_iter().enumerate() {
        // Each message has its entry at the same position.
        if let Some(UndefinedLayer { layer, .. }) = entries.get(i) {
            layers.push(format!("{layer:?}"));
            minor = Some(warning);
        } else {
            own.push(warning);
        }
    }
    if layers.len() < 2 {
        return (own, minor);
    }
    let more = match layers.len().saturating_sub(8) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    let line = format!(
        "{} layers are used but not defined in the drawing: {}{more}; default colour and visibility are assumed. \
         Define them or re-export to preserve those",
        layers.len(),
        layers[..layers.len().min(8)].join(", ")
    );
    (own, Some(line))
}

/// Where the lines are that do not close, what would close them, and which layers to
/// cut if they are no outlines.
fn open_lines(report: &crate::import::ImportReport) -> String {
    let open = &report.open_contours;
    let shown: Vec<_> = open.iter().take(4).map(|line| line.describe()).collect();
    let mut said = shown.join("; ");
    if let more @ 1.. = open.len() - shown.len() {
        said += &format!("; and {more} more");
        let limits: Option<Vec<f64>> = open.iter().map(|l| l.suggested_close_gaps_mm).collect();
        said += &match limits {
            Some(limits) => {
                let widest = limits.into_iter().fold(0.0, f64::max);
                format!(": enable Close gaps up to {widest:.6} mm")
            }
            None => ", not all of which can be closed (automatic repair is limited to 1 mm)".into(),
        };
    }
    said +=
        ". If these are score or construction paths, exclude their layer/colour and import again";
    let named = |layers: &[&str]| {
        let names: Vec<_> = layers.iter().take(8).map(|l| format!("{l:?}")).collect();
        names.join(", ") + if layers.len() > 8 { ", ..." } else { "" }
    };
    let on: std::collections::BTreeSet<_> = open.iter().map(|l| l.layer.as_str()).collect();
    let others: Vec<_> = (report.layers.iter())
        .filter(|l| l.selected_entities > 0 && !on.contains(l.name.as_str()))
        .map(|l| l.name.as_str())
        .collect();
    if !others.is_empty() {
        said += &format!(
            ". They are on {}: if that is not cut, choose the layers to cut: {}",
            named(&on.into_iter().collect::<Vec<_>>()),
            named(&others)
        );
    }
    said
}

/// Every part needs an id of its own: a request that names a shared one could only
/// mean one of the parts.
fn check_ids(parts: &[LibraryPart]) -> Result<()> {
    let mut seen = HashMap::new();
    for part in parts {
        if let Some(first) = seen.insert(part.id.as_str(), part) {
            let said = |p: &LibraryPart| match p.source.rsplit_once('#') {
                Some((file, drawn)) => format!("{drawn:?} in {file}"),
                None => p.source.clone(),
            };
            bail!(
                "two parts are called {:?}: {} and {}. Import their drawings together, or give one of the files another name",
                part.id,
                said(first),
                said(part)
            );
        }
    }
    Ok(())
}

impl Library {
    /// The sheet outline that a part repeats: a drawing of a leftover alone
    /// gives both, and its outline is stock, not something to cut out.
    pub fn same_as_sheet(&self, part: &LibraryPart) -> Option<&SheetOutline> {
        let [x0, y0, x1, y1] = part.bounds_mm;
        self.sheet_outlines.iter().find(|s| {
            let area: f64 = s.outline_mm.iter().map(crate::curves::polygon_area).sum();
            self.file_in(&s.source) == self.file_in(&part.source)
                && (s.width_mm - (x1 - x0)).abs() < 0.01
                && (s.height_mm - (y1 - y0)).abs() < 0.01
                && (area - part.area_mm2).abs() <= 1e-4 * part.area_mm2
        })
    }

    /// Whether a layout has parts with engraving, which quotes do not time.
    pub fn engraves(&self, layout: &nestbolt_validator::job::Layout) -> bool {
        let engraved = |id: &str| {
            self.parts.iter().any(|p| {
                let mut elements = p.artwork.iter().flat_map(|a| &a.elements);
                p.id == id && elements.any(|e| e.layer.is_some())
            })
        };
        layout.placements.iter().any(|p| engraved(&p.part_id))
    }

    /// The lines a part engraves, as polylines within 0.05 mm, in the part's
    /// frame (mm, Y up). Live text has none.
    pub fn engraved_lines(&self, part_id: &str) -> Vec<Vec<[f64; 2]>> {
        use crate::import::engraving::{Mark, mark};
        let parts = self.parts.iter().filter(|p| p.id == part_id);
        parts
            .flat_map(|p| p.artwork.iter().flat_map(|a| &a.elements))
            .filter_map(|e| mark(e).ok().flatten())
            .flat_map(|e| match e.mark {
                Mark::Lines(lines) => lines,
                Mark::Text { .. } => vec![],
            })
            .filter_map(|line| {
                let (mut points, mut from) = (vec![line.start], line.start);
                for segment in &line.segments {
                    segment.flatten(from, 0.05, &mut points).ok()?;
                    from = segment.end();
                }
                Some(points)
            })
            .collect()
    }

    /// The drawings of the requested parts whose size is a guess: SVGs without
    /// a real page size and small DXFs without units, read at the default scale.
    pub fn guessed_sizes(&self, request: &Request) -> Vec<String> {
        use crate::import::ImportEntry;
        let guessed = |f: &&FileImportReport| {
            (f.report.entries.iter()).any(|e| {
                matches!(
                    e,
                    ImportEntry::PageSizeMissing | ImportEntry::PossibleInches
                )
            })
        };
        let wanted = self.wanted(request);
        let used = |file: &str| {
            (self.parts.iter())
                .any(|part| self.file_of(part) == file && wanted.iter().any(|p| p.id == part.id))
        };
        (self.imports.iter().filter(guessed))
            .map(|f| f.file.clone())
            .filter(|file| used(file))
            .collect()
    }

    /// What the DXF files of a layout engrave, and what they leave out. Sheets
    /// of `request` that are already cut have no files.
    pub fn engraving(
        &self,
        request: &Request,
        layout: &nestbolt_validator::job::Layout,
    ) -> Option<EngravingReport> {
        use crate::import::engraving::{dxf_layer, layer_colors, length};
        if self.lightburn.is_some() {
            return None;
        }
        let colors = layer_colors(self.parts.iter().filter_map(|p| p.artwork.as_ref()));
        let mut layers = std::collections::BTreeMap::<String, EngravingLayer>::new();
        let mut svg_only_copies = 0;
        for part in &self.parts {
            let elements = part.artwork.iter().flat_map(|a| &a.elements);
            let copies = (layout.placements.iter())
                .filter(|p| p.part_id == part.id && !request.cut_sheets.contains(&p.sheet_id))
                .count() as u32;
            if copies == 0 {
                continue;
            }
            let mut own = std::collections::BTreeSet::new();
            let mut left_out = false;
            for element in elements {
                match &element.layer {
                    None => left_out = true,
                    Some(layer) => {
                        let layer = dxf_layer(layer);
                        let key = layer.to_lowercase();
                        let entry = layers.entry(key.clone()).or_insert_with(|| EngravingLayer {
                            layer: layer.to_owned(),
                            color: colors[&key].0.to_owned(),
                            copies: 0,
                            length_mm: 0.0,
                        });
                        entry.length_mm += length(element) * f64::from(copies);
                        if own.insert(key) {
                            entry.copies += copies;
                        }
                    }
                }
            }
            svg_only_copies += if left_out { copies } else { 0 };
        }
        (!layers.is_empty() || svg_only_copies > 0).then(|| EngravingReport {
            layers: layers.into_values().collect(),
            svg_only_copies,
        })
    }

    /// Import SVG and DXF files, given by name and content; part ids are
    /// `<file stem>-<n>`.
    pub fn import(files: &[(String, String)], options: &ImportOptions) -> Result<Self> {
        let file = |(name, text): &(String, String)| DrawingFile {
            name: name.clone(),
            text: text.clone(),
            ..Default::default()
        };
        Self::import_files(&files.iter().map(file).collect::<Vec<_>>(), options)
    }

    /// The same for files that may have a scale and layers of their own, and names
    /// from [`name_files`]. Part ids of files that share a stem tell them apart, as
    /// `bracket.svg-1` does.
    pub fn import_files(files: &[DrawingFile], options: &ImportOptions) -> Result<Self> {
        Self::read(files, options, true)
    }

    fn read(files: &[DrawingFile], options: &ImportOptions, discover_sheets: bool) -> Result<Self> {
        if let Some(project) = files.iter().find(|f| lightburn::is_project(&f.name)) {
            ensure!(
                files.len() == 1,
                "open one LightBurn project at a time; its layer settings cannot be combined with another drawing"
            );
            let options = project.options(options);
            return Self::import_lightburn(&project.name, &project.text, &options);
        }
        let mut parts = vec![];
        let mut warnings = vec![];
        // Common and rarely important, so these follow every other message.
        let mut minor = vec![];
        let mut imports = vec![];
        let mut sheet_outlines = vec![];
        // Also those of parts that became holes of a solid one.
        let mut known = std::collections::BTreeSet::new();
        for (file, called) in files.iter().zip(drawing_names::told_apart(files)) {
            let (name, text) = (&called.name, &file.text);
            // The file knows its parts by their number alone.
            let solid: Vec<_> = (options.solid_parts.iter().flatten())
                .filter_map(|id| drawing_names::number_of(id, &called.stem))
                .map(|n| format!("part-{n}"))
                .collect();
            let own = ImportOptions {
                solid_parts: (!solid.is_empty()).then_some(solid),
                ..file.options(options)
            };
            let options = &own;
            let lower = name.to_ascii_lowercase();
            let mut import: Import = if !(lower.ends_with(".svg") || lower.ends_with(".dxf")) {
                bail!("{name}: only .svg and .dxf files can be imported")
            } else if !discover_sheets {
                import_stock(name, text, options)
            } else if lower.ends_with(".svg") {
                import_svg(text, options)
            } else {
                import_dxf(text, options)
            }
            .with_context(|| format!("cannot import {name}"))?;
            // Low-level imports retain partial geometry for inspection. A
            // nesting library must not silently omit selected cutting paths.
            if !import.report.open_contours.is_empty() {
                bail!(
                    "cannot import {name}: {} selected contour(s) remain open; no partial library was created. {}",
                    import.report.open_contours.len(),
                    open_lines(&import.report)
                );
            }
            let id = |part: &str| match part.strip_prefix("part-") {
                Some(n) => format!("{}-{n}", called.stem),
                None => part.to_owned(),
            };
            for (entry, message) in std::iter::zip(&mut import.report.entries, &mut import.warnings)
            {
                for part in entry.parts_mut() {
                    *part = id(part);
                    known.insert(part.clone());
                }
                if let Some(words) = entry.words() {
                    *message = words;
                }
            }
            known.extend(import.parts.iter().map(|p| id(&p.id)));
            if discover_sheets {
                let layers = sheet::outline_layers(&import.report, options.sheet_layers.as_deref());
                if !layers.is_empty() {
                    let selected = ImportOptions {
                        layers: Some(layers),
                        colors: None,
                        sheet_layers: None,
                        engrave_layers: None,
                        solid_parts: None,
                        ..options.clone()
                    };
                    match SheetImport::read_called(&called, text, &selected) {
                        Ok(sheets) => {
                            let holes = (sheets.outlines.iter().flat_map(|s| &s.outline_mm))
                                .map(|p| p.holes.len())
                                .sum();
                            let inside = match holes {
                                0 => String::new(),
                                1 => ", with 1 hole or bad spot".into(),
                                n => format!(", with {n} holes or bad spots"),
                            };
                            warnings.push(format!("{name}: sheet_outline_available: {} stock outline(s) can be used as sheets{inside}; cut selection is unchanged", sheets.outlines.len()));
                            // Lines inside the outline that are parts are no loss.
                            warnings.extend(sheets.left_out(&import.report));
                            sheet_outlines.extend(sheets.outlines);
                        }
                        Err(error) if options.sheet_layers.is_some() => return Err(error),
                        Err(error) => warnings.push(format!(
                            "{name}: SHEET outline could not be used as stock: {error:#}"
                        )),
                    }
                }
            }
            let (own, undefined) = undefined_layers(import.warnings, &import.report.entries);
            warnings.extend(own.into_iter().map(|w| format!("{name}: {w}")));
            minor.extend(undefined.map(|w| format!("{name}: {w}")));
            for p in import.parts {
                let source = format!("{name}#{}", p.source);
                parts.push(LibraryPart::imported(id(&p.id), source, p));
            }
            let plain = drawing_names::plain_stem(name) == called.stem;
            // Not from the number that tells two files apart.
            let number = quantity_in_name(called.given_name.as_deref().unwrap_or(name));
            imports.push(FileImportReport {
                file: called.name,
                stem: (!plain).then_some(called.stem),
                given_name: called.given_name,
                report: import.report,
                quantity_in_name: number,
            });
        }
        let mut artworks: Vec<_> = parts
            .iter_mut()
            .filter_map(|p| {
                let dxf = p.source.to_ascii_lowercase().contains(".dxf#");
                p.artwork.as_mut().map(|a| (a, dxf))
            })
            .collect();
        crate::import::engraving::separate(options, &mut artworks);
        for id in options.solid_parts.iter().flatten() {
            let own = id.strip_suffix("-mirrored").unwrap_or(id);
            ensure!(
                known.contains(own),
                "solid_parts: unknown part id {id:?}; these files have: {}",
                known
                    .iter()
                    .take(20)
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        let mut copied = std::collections::HashSet::new();
        for id in options.mirrored_copies.iter().flatten() {
            ensure!(
                copied.insert(id),
                "name each part once in mirrored_copies: {id}-mirrored is there twice"
            );
            let at = parts.iter().position(|p| p.id == *id).with_context(|| {
                let known: Vec<_> = parts.iter().take(20).map(|p| p.id.as_str()).collect();
                format!(
                    "mirrored_copies: unknown part id {id:?}; these files have: {}",
                    known.join(", ")
                )
            })?;
            let copy = parts[at].mirrored()?;
            // Beside its original.
            parts.insert(at + 1, copy);
        }
        // A layer of one file need not be in the others, but a misspelt one is in none.
        let layers = || imports.iter().flat_map(|f| &f.report.layers);
        let colors = || imports.iter().flat_map(|f| &f.report.colors);
        for name in options.engrave_layers.iter().flatten() {
            use crate::import::engraving::{OPEN, TEXT, names_color};
            ensure!(
                layers().any(|l| l.name.to_lowercase() == name.to_lowercase())
                    || colors().any(|c| names_color(name, &c.name))
                    || name.eq_ignore_ascii_case(TEXT)
                    || name.eq_ignore_ascii_case(OPEN),
                "unknown engraving layer or colour {name:?}; choose from: {}",
                layers()
                    .chain(colors())
                    .map(|l| l.name.as_str())
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        check_ids(&parts)?;
        Ok(Self {
            version: 1,
            tolerance: options.tolerance,
            parts,
            warnings: [warnings, minor].concat(),
            imports,
            sheet_outlines,
            lightburn: None,
            listed: vec![],
        })
    }

    /// The parts that a request nests. Without any of its own: what the parts list
    /// asks for, or every part once. A drawing of a leftover is a sheet and no
    /// part, unless there is nothing else.
    pub fn wanted(&self, request: &Request) -> Vec<RequestPart> {
        if !request.parts.is_empty() {
            let asked = request.parts.iter().filter(|p| p.quantity > 0);
            return asked.cloned().collect();
        }
        if !self.listed.is_empty() {
            let upright = request.sheets.first().is_some_and(|sheet| {
                let outline = (sheet.from_import.as_ref())
                    .and_then(|id| self.sheet_outlines.iter().find(|s| s.id == *id));
                // The grain of a roll runs along it.
                outline.map_or(sheet.roll || sheet.height_mm > sheet.width_mm, |s| {
                    s.height_mm > s.width_mm
                })
            });
            return self.listed.iter().map(|p| p.wanted(upright)).collect();
        }
        let once = |p: &LibraryPart| {
            let listed = ListedPart {
                id: p.id.clone(),
                quantity: 1,
                grain: None,
            };
            listed.wanted(false)
        };
        let parts = || self.parts.iter();
        if parts().all(|p| self.same_as_sheet(p).is_some()) {
            return parts().map(once).collect();
        }
        parts()
            .filter(|p| self.same_as_sheet(p).is_none())
            .map(once)
            .collect()
    }
}

/// Reading a part checks its stored SVG artwork, which a library edited by
/// hand or received from someone else may have changed; a bad element refuses
/// the library and names the part.
impl<'de> Deserialize<'de> for LibraryPart {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Fields {
            id: String,
            source: String,
            #[serde(default)]
            name: Option<String>,
            outer: Contour,
            holes: Vec<Contour>,
            polygon: nestbolt_validator::Polygon,
            #[serde(default)]
            components: Vec<nestbolt_validator::Polygon>,
            area_mm2: f64,
            bounds_mm: [f64; 4],
            #[serde(default)]
            artwork: Option<crate::import::StoredArtwork>,
        }
        let f = Fields::deserialize(deserializer)?;
        let artwork = f.artwork.map(|a| a.check()).transpose().map_err(|why| {
            serde::de::Error::custom(format!(
                "part {:?}: unsafe or invalid SVG artwork: {why}",
                f.id
            ))
        })?;
        Ok(Self {
            id: f.id,
            source: f.source,
            name: f.name,
            outer: f.outer,
            holes: f.holes,
            polygon: f.polygon,
            components: f.components,
            area_mm2: f.area_mm2,
            bounds_mm: f.bounds_mm,
            artwork,
        })
    }
}

impl LibraryPart {
    fn imported(id: String, source: String, part: crate::import::ImportedPart) -> Self {
        Self {
            id,
            source,
            name: part.name,
            outer: part.outer,
            holes: part.holes,
            polygon: part.polygon,
            components: vec![],
            area_mm2: part.area,
            bounds_mm: part.bounds,
            artwork: part.artwork,
        }
    }

    pub fn geometry(&self) -> &[nestbolt_validator::Polygon] {
        if self.components.is_empty() {
            std::slice::from_ref(&self.polygon)
        } else {
            &self.components
        }
    }

    /// The part's mirror image as a part of its own, such as the right side to a
    /// left one: `<id>-mirrored`, with the engraving, pockets and holes of its
    /// layers in place. Lettering keeps its place and stays readable; text that
    /// the drawing has as shapes is reversed.
    pub fn mirrored(&self) -> Result<Self> {
        ensure!(
            self.components.is_empty(),
            "part {}: copies of LightBurn groups cannot be mirrored here; mirror them in LightBurn",
            self.id
        );
        // Left and right change places within the same bounds.
        let mirror = crate::curves::Affine {
            m: [[-1.0, 0.0], [0.0, 1.0]],
            t: [self.bounds_mm[0] + self.bounds_mm[2], 0.0],
        };
        // Reversed too, which keeps outer rings counter-clockwise and holes clockwise.
        let ring = |ring: &Vec<[f64; 2]>| ring.iter().rev().map(|p| mirror.apply(*p)).collect();
        let artwork = (self.artwork.as_ref())
            .map(|a| -> Result<_> {
                Ok(crate::import::PartArtwork {
                    contour_colors: a.contour_colors.clone(),
                    elements: (a.elements.iter())
                        .map(|e| crate::import::engraving::mirrored(e, &mirror))
                        .collect::<Result<_, _>>()
                        .map_err(|why| {
                            anyhow::anyhow!("part {} cannot be mirrored: {why}", self.id)
                        })?,
                })
            })
            .transpose()?;
        Ok(Self {
            id: format!("{}-mirrored", self.id),
            source: format!("{} (mirrored)", self.source),
            name: self.name.clone(),
            outer: self.outer.transformed(&mirror),
            holes: self.holes.iter().map(|h| h.transformed(&mirror)).collect(),
            polygon: nestbolt_validator::Polygon {
                outer: ring(&self.polygon.outer),
                holes: self.polygon.holes.iter().map(ring).collect(),
            },
            components: vec![],
            area_mm2: self.area_mm2,
            bounds_mm: self.bounds_mm,
            artwork,
        })
    }

    pub fn hole_count(&self) -> usize {
        self.geometry().iter().map(|p| p.holes.len()).sum()
    }

    /// Width, height and number of its holes that are alike to 0.01 mm, the most frequent first.
    pub fn hole_sizes_mm(&self) -> Vec<(f64, f64, usize)> {
        let mut sizes: Vec<(f64, f64, usize)> = vec![];
        for hole in self.geometry().iter().flat_map(|p| &p.holes) {
            let side = |axis: usize| {
                let (low, high) = hole.iter().fold((f64::MAX, f64::MIN), |(l, h), p| {
                    (l.min(p[axis]), h.max(p[axis]))
                });
                high - low
            };
            let (w, h) = (side(0), side(1));
            // By distance, not by rounding: 1/8 inch, 3.175 mm, lies on an edge of that.
            match (sizes.iter_mut()).find(|s| (s.0 - w).abs() < 0.01 && (s.1 - h).abs() < 0.01) {
                Some(size) => size.2 += 1,
                None => sizes.push((w, h, 1)),
            }
        }
        sizes.sort_by_key(|s| std::cmp::Reverse(s.2));
        sizes
    }
}

/// What the DXF files of a layout engrave.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct EngravingReport {
    pub layers: Vec<EngravingLayer>,
    /// Copies with text, lines or images that only the SVG files have, since
    /// `engrave_layers` names neither their layer nor their colour.
    pub svg_only_copies: u32,
}

/// One engraving layer of the DXF files.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct EngravingLayer {
    pub layer: String,
    /// The layer's colour, `#rrggbb`.
    pub color: String,
    /// Copies of parts with engraving on it.
    pub copies: u32,
    /// Length of its lines on all of them, without the moves between.
    pub length_mm: f64,
}

impl EngravingReport {
    /// The report in words, for a summary.
    pub fn note(&self) -> String {
        let mut out = String::new();
        if !self.layers.is_empty() {
            let layers: Vec<_> = (self.layers.iter())
                .map(|l| format!("{} ({}) on {} part(s)", l.layer, l.color, l.copies))
                .collect();
            out = format!(
                " Engraved, not cut, in the DXF files: {}. Go by the layer names: a colour may differ from the drawing's.",
                layers.join(", ")
            );
        }
        if self.svg_only_copies > 0 {
            out.push_str(&format!(
                " {} part(s) have text, lines or images that are missing from the DXF files: to engrave them, import again with their layer or colour, or \"text\" for all text and \"open\" for open lines, in engrave_layers.",
                self.svg_only_copies
            ));
        }
        out
    }
}

/// The `report.json` written beside `job.json` and `layout.json` by the CLI and
/// the MCP server's `nest`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct NestReport {
    pub version: u32,
    pub algorithm: String,
    /// The seed of this layout: of several searches, the best one's.
    pub seed: u64,
    /// Searches run side by side, with this many seeds from the requested one on.
    pub searches: u32,
    pub time_budget_s: f64,
    pub elapsed_s: f64,
    /// Whether the same inputs, seed and number of searches reproduce this layout exactly: true
    /// only for a deterministic work budget that finished before the real-time
    /// limit.
    pub repeatable: bool,
    /// The search was stopped by hand, with Ctrl+C: this is the best layout it had
    /// found by then.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stopped: bool,
    pub work_version: String,
    /// Copies placed inside the holes of other parts.
    pub parts_in_holes: u32,
    /// Why the fixed-sheet search did not apply; the general search ran instead.
    pub unsupported: Option<String>,
    /// Exported sheets, relative to the report's directory.
    pub files: Vec<String>,
    /// The job sheet to print, beside them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_sheet: Option<String>,
    /// The table of which parts are on which sheet, beside them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parts_table: Option<String>,
    pub validation: nestbolt_validator::job::Report,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub common_line: Option<Vec<crate::common_line::Report>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lead_in: Option<crate::lead_in::LayoutPlan>,
    /// Applied translations in layout sheet order, when a placement anchor was requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placement_anchor: Option<Vec<AnchorMove>>,
    /// The pieces to cut off the rolls of the request.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cut_off: Vec<CutOff>,
    /// Engraving layers of the DXF files, and what those files leave out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engraving: Option<EngravingReport>,
    /// The labels in the cut files, and the parts without one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<LabelReport>,
    /// Drawings that do not say how big they are, read at the default scale:
    /// their parts may have the wrong size.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guessed_sizes: Vec<String>,
    /// Everything the import said about the library's drawings and parts list:
    /// layers left out, scales that are a guess, open lines, rows without a part.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<ImportWarning>,
    /// The parts without a place, when the layout is not complete and the request
    /// allows that. `validation.valid` is false then, and its `metrics` are here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<Missing>,
    /// The parts that a fill mode left out, when the request has several.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<MissingPart>,
    /// The time ended before every part had been tried, so more of them may fit.
    #[serde(default, skip_serializing_if = "is_false")]
    pub cut_short: bool,
}

/// `NestReport::guessed_sizes` in words, for a summary.
pub fn guessed_sizes_note(files: &[String]) -> String {
    if files.is_empty() {
        return String::new();
    }
    format!(
        " CHECK THE SIZE before cutting: {} not say how big {}, so the scale of {} parts is a guess. If it is wrong, import again with the right one.",
        match files {
            [file] => format!("{file} does"),
            [files @ .., last] => format!("{} and {last} do", files.join(", ")),
            [] => unreachable!(),
        },
        if files.len() == 1 {
            "it is"
        } else {
            "they are"
        },
        if files.len() == 1 { "its" } else { "their" },
    )
}

impl NestReport {
    /// What to add to a summary about parts without a place: why, and what helps.
    pub fn missing_note(&self) -> String {
        match &self.missing {
            Some(missing) => missing.note(),
            None if self.cut_short => {
                " The time ended before every part had been tried, so more may fit: allow more time."
                    .into()
            }
            None => String::new(),
        }
    }

    pub fn new(result: crate::sheets::SheetResult, time_budget_s: f64, files: Vec<String>) -> Self {
        Self {
            version: 1,
            algorithm: result.algorithm.to_owned(),
            seed: result.seed,
            searches: 1,
            time_budget_s,
            elapsed_s: result.elapsed_seconds,
            repeatable: result.repeatable,
            stopped: false,
            work_version: crate::clock::WORK_VERSION.to_owned(),
            parts_in_holes: result.riders,
            unsupported: result.unsupported,
            files,
            job_sheet: None,
            parts_table: None,
            cut_short: result.cut_short,
            validation: result.validation,
            common_line: None,
            lead_in: None,
            placement_anchor: None,
            cut_off: vec![],
            engraving: None,
            labels: None,
            guessed_sizes: vec![],
            warnings: vec![],
            missing: None,
            left_out: vec![],
        }
    }
}

fn default_quantity() -> u32 {
    1
}

fn default_rotations() -> Rotations {
    Rotations::List {
        degrees: vec![0.0, 90.0, 180.0, 270.0],
    }
}

fn default_priority() -> f64 {
    1.0
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RequestPart {
    /// A library part id.
    pub id: String,
    /// What to call this part on the job sheet, on labels and in reports. Without
    /// it: its file's name, or its name in the drawing. Releases up to v0.5.0 refuse
    /// this field as unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Copies to place. 0 leaves the part out this time; releases up to v0.5.0
    /// refuse it.
    #[serde(default = "default_quantity")]
    pub quantity: u32,
    #[serde(default = "default_rotations")]
    pub rotations: Rotations,
    /// Allow mirrored placements. Refused for a part whose artwork has
    /// elements (scores, engraves, text), which would be written reversed.
    #[serde(default)]
    pub allow_mirror: bool,
    /// For mode `fill_priority`, which places the parts with the higher number
    /// first. The other modes ignore it.
    #[serde(default = "default_priority")]
    pub priority: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RequestSheet {
    pub id: Option<String>,
    /// What the job sheet calls it, such as what is written on a leftover. Releases
    /// up to v0.5.0 refuse this field as unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// An imported stock-outline id from Library.sheet_outlines. Omit dimensions
    /// to use its measured size, or supply those same dimensions explicitly.
    #[serde(default)]
    pub from_import: Option<String>,
    #[serde(default)]
    pub width_mm: f64,
    #[serde(default)]
    pub height_mm: f64,
    /// Available sheets of this size; absent means unlimited.
    pub count: Option<u32>,
    #[serde(default)]
    pub margins_mm: Margins,
    /// Areas that must stay clear (knots, damage, clamps), in sheet coordinates.
    #[serde(default)]
    pub defects_mm: Vec<nestbolt_validator::Polygon>,
    /// A remnant's usable outline inside its width × height; empty means the
    /// whole rectangle.
    #[serde(default)]
    pub outline_mm: Vec<nestbolt_validator::Polygon>,
    /// Curve-to-polygon error of an imported stock outline. Edge clearance is
    /// increased by this error as well as the part-library curve tolerance.
    #[serde(default)]
    pub outline_tolerance_mm: f64,
    /// Fill these sheets before any other, such as a leftover to use up; needs a
    /// `count`. Without it the search uses the least material overall, whatever
    /// the order of the sheets, and may leave a leftover unused. The other sheets
    /// then take what is left. Not with `placement_anchor`. Releases up to v0.5.0
    /// refuse this field as unknown.
    #[serde(default, skip_serializing_if = "is_false")]
    pub use_first: bool,
    /// A roll: `width_mm` goes across it, and the parts are packed from its end.
    /// `height_mm` is the length there is of it; without one it is as long as needed.
    /// The report says how much to cut off, and the files show the piece of that
    /// length. Releases up to v0.5.0 refuse this field as unknown.
    #[serde(default, skip_serializing_if = "is_false")]
    pub roll: bool,
}

/// What to nest. Lengths are millimetres.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub name: Option<String>,
    /// Start with conservative bounding rectangles, then improve the layout.
    /// Off by default; may trade material quality for a quicker first layout.
    #[serde(default, skip_serializing_if = "is_false")]
    pub quick_start: bool,
    /// Off by default. After the search, each plain rectangular sheet's layout moves
    /// as one piece toward the bottom-left or bottom-right corner inside its margins
    /// and edge spacing. Rotations, mirroring, gaps and sheet ids are kept. Sheets
    /// with defects or a remnant or imported outline stay in place. A move that
    /// worsens reported material, validation or the lead report is undone.
    /// `validate`, `export`, `offcut` and `quote` read the saved layout without
    /// checking its anchor. Releases up to v0.2.0 refuse this field as unknown.
    #[serde(default, skip_serializing_if = "PlacementAnchor::is_none")]
    pub placement_anchor: PlacementAnchor,
    /// Parts to place. Without any: what the library's parts list asks for, or
    /// every library part once.
    #[serde(default)]
    pub parts: Vec<RequestPart>,
    pub sheets: Vec<RequestSheet>,
    /// Minimum gap between parts (kerf plus margin).
    #[serde(default)]
    pub spacing_mm: f64,
    /// Optional compensated common-line cutting. Its kerf replaces part spacing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub common_line: Option<crate::common_line::Options>,
    /// Reserve cutting leads, choose contour starts and export LEADIN for review.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_in: Option<crate::lead_in::Options>,
    /// Minimum gap between parts and the sheet edge or a defect.
    #[serde(default)]
    pub edge_spacing_mm: f64,
    /// `all` places every part. The fill modes leave out, on purpose, what does not
    /// fit on the sheets: `fill_area` covers the most area, and `fill_priority` takes
    /// the parts with the highest `priority` first.
    #[serde(default = "default_mode")]
    pub mode: Mode,
    /// For mode `all`: without a place for every part, take the best layout found
    /// instead of failing. Parts that fit no sheet are left out, and the others are
    /// nested without them. The report then says `valid: false` and lists what is
    /// `missing`, and `export`, `offcut` and `quote` accept the layout as it is.
    /// Releases up to v0.5.0 refuse this field as unknown.
    #[serde(default, skip_serializing_if = "is_false")]
    pub allow_missing: bool,
    /// Placements to keep where they are, as a layout: the `layout.json`
    /// of an earlier nest, or some of its placements with their sheets. The kept
    /// parts count toward the quantities; the remaining copies are placed around
    /// them, first on the kept sheets and then on further sheets, and a sheet
    /// `count` includes the kept sheets. Kept placements must themselves be a
    /// valid layout for this request apart from being complete. Holes of kept
    /// parts stay empty, the common-line search bonus applies only on further
    /// sheets, and `placement_anchor` is refused. Reading a kept coordinate from
    /// JSON can change its last binary digit, far below any cutting accuracy. `validate`, `export`, `offcut`
    /// and `quote` read the saved layout without looking at this field.
    /// Releases up to v0.2.0 refuse this field as unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<nestbolt_validator::job::Layout>,
    /// Sheets of `keep` that are already cut, by sheet id: nothing is added to
    /// them, and no cut files are written for them. Releases up to v0.5.0
    /// refuse this field as unknown.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cut_sheets: Vec<String>,
    /// Write each part's number or name on its pieces, on layer LABEL of the SVG and
    /// DXF files. It changes these files and nothing about the layout, so `export`
    /// can add it to a finished run. Releases up to v0.5.0 refuse this field as
    /// unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Labels>,
}

fn default_mode() -> Mode {
    Mode::All
}

pub(crate) fn is_false(value: &bool) -> bool {
    !value
}

impl Request {
    /// Keep only the sheets of `layout` that are already cut. Copies on its
    /// other sheets are nested again.
    pub fn keep_cut_sheets(
        &mut self,
        mut layout: nestbolt_validator::job::Layout,
        cut: Vec<String>,
    ) -> Result<()> {
        for id in &cut {
            ensure!(
                layout.sheets.iter().any(|s| s.id == *id),
                "the layout has no sheet {id:?}; it has {}",
                layout
                    .sheets
                    .iter()
                    .map(|s| s.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        layout.sheets.retain(|s| cut.contains(&s.id));
        layout.placements.retain(|p| cut.contains(&p.sheet_id));
        self.keep = Some(layout);
        self.cut_sheets = cut;
        Ok(())
    }

    /// What to add to a result's summary about sheets that are already cut.
    pub fn cut_sheets_note(&self) -> String {
        match self.cut_sheets.len() {
            0 => String::new(),
            n => format!(
                " Already cut, so unchanged and without new cut files: {}{}.",
                self.cut_sheets[..n.min(8)].join(", "),
                if n > 8 { " and others" } else { "" }
            ),
        }
    }

    pub fn common_line_reports(
        &self,
        library: &Library,
        layout: &nestbolt_validator::job::Layout,
    ) -> Result<Option<Vec<crate::common_line::Report>>> {
        self.common_line
            .map(|options| {
                let (job, curves) = self.job(library)?;
                crate::common_line::analyze(&job, layout, &curves, options)
            })
            .transpose()
    }

    /// Derive the polygon job and the exact outlines for export. Clearances
    /// grow by the library tolerance so the true curves keep the requested gaps.
    pub fn job(&self, library: &Library) -> Result<(Job, HashMap<String, Outline>)> {
        self.job_and_defect_clearance(library)
            .map(|(job, outlines, _)| (job, outlines))
    }

    /// [`Request::job`], and the part clearance of a sheet with defects. Kept
    /// parts become defects of their sheet, which the request's own sheets do
    /// not show, so a kept sheet's search takes this clearance.
    pub(crate) fn job_and_defect_clearance(
        &self,
        library: &Library,
    ) -> Result<(Job, HashMap<String, Outline>, f64)> {
        if let Some(options) = self.lead_in {
            options.validate()?;
            if let Some(common) = self.common_line {
                ensure!(
                    !common.tool_paths,
                    "lead allowances need part outlines; tool-path common lines cannot add leads"
                );
                ensure!(
                    (common.kerf_mm - options.kerf_mm).abs() < 1e-9,
                    "common-line and lead allowances must use the same kerf"
                );
            }
        }
        if let Some(options) = self.common_line {
            options.validate()?;
            ensure!(
                library.lightburn.is_none(),
                "common-line toolpaths use SVG/DXF cutting outlines; export the cuts from LightBurn as SVG/DXF and import them here. Editable project exports retain their original layers and settings"
            );
        }
        ensure!(!self.sheets.is_empty(), "add at least one sheet size");
        ensure!(
            self.spacing_mm >= 0.0 && self.edge_spacing_mm >= 0.0,
            "spacing must be zero or positive"
        );
        check_ids(&library.parts)?;
        let by_id: HashMap<&str, &LibraryPart> =
            library.parts.iter().map(|p| (p.id.as_str(), p)).collect();
        // Original project XML is authoritative for both solver geometry and
        // preserving exports, even when a library JSON has been edited.
        let lightburn_geometry = library.lightburn_geometry()?;
        let wanted = library.wanted(self);
        ensure!(
            !wanted.is_empty(),
            "nothing to nest: every part's quantity is 0"
        );
        let total: u64 = wanted.iter().map(|w| u64::from(w.quantity)).sum();
        let most = wanted.iter().max_by_key(|w| w.quantity);
        let most = most.map(|w| format!("{} × {}", w.quantity, w.id));
        ensure!(
            total <= u64::from(MAX_COPIES),
            "the quantities add up to {total} parts, and one nest takes at most {MAX_COPIES}: \
             the most are {}",
            most.unwrap_or_default()
        );
        let mut parts = vec![];
        let mut outlines = HashMap::new();
        for w in &wanted {
            let p = by_id.get(w.id.as_str()).with_context(|| {
                let known: Vec<String> = library
                    .parts
                    .iter()
                    .take(20)
                    .map(|p| match p.source.split_once('#') {
                        Some((_, name)) => format!("{} ({name})", p.id),
                        None => p.id.clone(),
                    })
                    .collect();
                let more = library.parts.len().saturating_sub(known.len());
                let message = format!(
                    "unknown part id {:?}; use one returned by import_parts: {}{}",
                    w.id,
                    known.join(", "),
                    if more > 0 {
                        format!(" and {more} more")
                    } else {
                        String::new()
                    }
                );
                Failure::part(FailureCode::Refused, &w.id, message)
            })?;
            ensure!(
                !w.allow_mirror || p.artwork.as_ref().is_none_or(|a| a.elements.is_empty()),
                "part {}: mirroring would put its scores, engraves and text on the back face, \
                 reversed; set allow_mirror to false for it. If you want its mirror image, such as the right side to a \
                 left one, import again with {:?} in mirrored_copies and nest {}-mirrored",
                w.id,
                w.id,
                w.id
            );
            parts.push(Part {
                id: w.id.clone(),
                quantity: w.quantity,
                geometry: match &lightburn_geometry {
                    Some(geometry) => geometry
                        .get(&w.id)
                        .context("unknown LightBurn unit; re-import the project")?
                        .clone(),
                    None => p.geometry().to_vec(),
                },
                rotations: w.rotations.clone(),
                allow_mirror: w.allow_mirror,
                priority: w.priority,
            });
            outlines.insert(
                w.id.clone(),
                Outline {
                    outer: p.outer.clone(),
                    holes: p.holes.clone(),
                    artwork: p.artwork.clone(),
                },
            );
        }
        for (i, s) in self.sheets.iter().enumerate().filter(|(_, s)| s.use_first) {
            ensure!(
                s.count.is_some(),
                "sheet {} is to be used first, so it needs a count: the number of them you have",
                s.id.clone()
                    .unwrap_or_else(|| format!("sheet-type-{}", i + 1))
            );
            ensure!(
                self.placement_anchor.is_none(),
                "use_first cannot be combined with placement_anchor yet; set one of them"
            );
        }
        let mut stock_tolerance = 0.0_f64;
        let stocks = self
            .sheets
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let (width, height, outline, tolerance) = if let Some(id) = &s.from_import {
                    let imported = library.sheet_outlines.iter().find(|p| &p.id == id)
                        .with_context(|| format!("unknown sheet outline {id:?}; use an id from the library's sheet_outlines"))?;
                    ensure!(s.outline_mm.is_empty() && s.outline_tolerance_mm == 0.0,
                        "sheet {id}: use from_import or an explicit outline, not both");
                    ensure!((s.width_mm == 0.0 || s.width_mm == imported.width_mm)
                        && (s.height_mm == 0.0 || s.height_mm == imported.height_mm),
                        "sheet {id}: omit width_mm/height_mm or use the imported dimensions; imported outlines are not rescaled");
                    (imported.width_mm, imported.height_mm, imported.outline_mm.clone(), imported.tolerance_mm)
                } else {
                    (s.width_mm, s.height_mm, s.outline_mm.clone(), s.outline_tolerance_mm)
                };
                let height = if s.roll && height == 0.0 { roll::AS_LONG_AS_NEEDED_MM } else { height };
                ensure!(!s.roll || (outline.is_empty() && s.defects_mm.is_empty()),
                    "a roll has no outline and no defects; give a leftover of it as a sheet");
                ensure!(!s.roll || s.height_mm > 0.0 || self.mode == Mode::All,
                    "a roll that is as long as needed cannot be filled: give the length that there is of it");
                // More than anybody asks for: a small drawing was made a large sheet.
                ensure!(tolerance.is_finite() && (0.0..=10.0).contains(&tolerance),
                    "sheet outline tolerance must be between 0 and 10 mm");
                stock_tolerance = stock_tolerance.max(tolerance);
                Ok(Stock {
                id: s
                    .id
                    .clone()
                    .unwrap_or_else(|| format!("sheet-type-{}", i + 1)),
                width,
                height,
                count: s.count,
                margins: s.margins_mm,
                outline,
                defects: s.defects_mm.clone(),
            })})
            .collect::<Result<Vec<_>>>()?;
        // Straight source segments have no flattening error. In common mode
        // they can meet at exactly one kerf, without a fictitious curve guard.
        // Curved drawings retain the original conservative error allowance.
        // Holes face other parts only when parts may go inside them, but
        // stock defects may always lie inside a hole.
        let allowance = |holes_count: bool| {
            let straight = outlines.values().all(|o| {
                let holes = if holes_count { &o.holes[..] } else { &[] };
                std::iter::once(&o.outer).chain(holes).all(|c| {
                    c.segments
                        .iter()
                        .all(|s| matches!(s, crate::curves::Segment::Line { .. }))
                })
            });
            if self.common_line.is_some() && straight {
                0.0
            } else {
                library.tolerance
            }
        };
        let tolerance = allowance(true);
        let edge_clearance = self.edge_spacing_mm + tolerance + stock_tolerance;
        let spacing = self.common_line.map_or(self.spacing_mm, |o| o.kerf_mm);
        let mut part_tolerance = allowance(self.common_line.is_some_and(|o| o.allow_part_in_hole));
        // On a sheet with defects, the search compacts a layout only when the
        // edge clearance is at most the part clearance. In kerf mode, holes
        // count when that needs them, as before; tool paths keep sharing
        // edges and leave such a layout uncompacted.
        let tool_paths = self.common_line.is_some_and(|o| o.tool_paths);
        let defect_part_tolerance =
            if !tool_paths && spacing + 2.0 * part_tolerance < edge_clearance {
                tolerance
            } else {
                part_tolerance
            };
        if stocks.iter().any(|s| !s.defects.is_empty()) {
            part_tolerance = defect_part_tolerance;
        }
        Ok((
            Job {
                version: 1,
                name: self.name.clone().unwrap_or_else(|| "nestbolt job".into()),
                units: Units::Mm,
                parts,
                stocks,
                clearance: spacing + 2.0 * part_tolerance,
                edge_clearance,
                mode: self.mode,
            },
            outlines,
            spacing + 2.0 * defect_part_tolerance,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_builds_a_checked_job_with_widened_clearances() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20">
            <rect x="0" y="0" width="10" height="10"/><circle cx="30" cy="10" r="5"/></svg>"#;
        let library = Library::import(
            &[("tabs.svg".into(), svg.into())],
            &ImportOptions::default(),
        )
        .unwrap();
        assert_eq!(library.parts.len(), 2);
        let request: Request = serde_json::from_value(serde_json::json!({
            "parts": [{"id": "tabs-1", "quantity": 3}, {"id": "tabs-2", "rotations": {"kind": "free"}}],
            "sheets": [{"width_mm": 100, "height_mm": 50, "margins_mm": {"left": 2, "right": 2, "bottom": 2, "top": 2}}],
            "spacing_mm": 1.0
        }))
        .unwrap();
        let (job, outlines) = request.job(&library).unwrap();
        assert_eq!(job.parts[0].quantity, 3);
        assert!((job.clearance - 1.01).abs() < 1e-12);
        assert_eq!(outlines.len(), 2);
        let empty = nestbolt_validator::job::Layout {
            version: 1,
            units: Units::Mm,
            sheets: vec![],
            placements: vec![],
        };
        // Only missing copies are reported for an empty layout.
        let report = nestbolt_validator::job::validate(&job, &empty).unwrap();
        assert!(report.violations.iter().all(|v| v.code == "quantity"));
        // A round hole adds no curve allowance unless parts may go inside it.
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20">
            <rect x="0" y="0" width="40" height="20"/><circle cx="20" cy="10" r="3"/></svg>"#;
        let holed = Library::import(
            &[("holed.svg".into(), svg.into())],
            &ImportOptions::default(),
        )
        .unwrap();
        let plain = serde_json::json!({"width_mm": 100, "height_mm": 50});
        let defect = serde_json::json!({"width_mm": 100, "height_mm": 50,
            "defects_mm": [{"outer": [[45, 20], [55, 20], [55, 30], [45, 30]]}]});
        let job_at = |sheet: &serde_json::Value, edge_mm: f64, common_line: serde_json::Value| {
            let request: Request = serde_json::from_value(serde_json::json!({
                "parts": [{"id": "holed-1", "quantity": 2}],
                "sheets": [sheet],
                "edge_spacing_mm": edge_mm,
                "common_line": common_line
            }))
            .unwrap();
            request.job(&holed).unwrap().0
        };
        let job = |sheet: &serde_json::Value, common_line| job_at(sheet, 0.0, common_line);
        let tool_paths = || serde_json::json!({"tool_paths": true});
        let in_holes = || serde_json::json!({"tool_paths": true, "allow_part_in_hole": true});
        let tol = holed.tolerance;
        assert!(tol > 0.0);
        assert_eq!(job(&plain, tool_paths()).clearance, 0.0);
        assert!((job(&plain, in_holes()).clearance - 2.0 * tol).abs() < 1e-12);
        assert_eq!(
            job(&plain, serde_json::json!({"kerf_mm": 0.2})).clearance,
            0.2
        );
        // Stock defects may still lie inside the hole.
        assert!((job(&plain, tool_paths()).edge_clearance - tol).abs() < 1e-12);
        // The search compacts a sheet with defects only when the edge
        // clearance is at most the part clearance. Kerf mode keeps the hole
        // allowance when that needs it, and only then.
        let kerf = || serde_json::json!({"kerf_mm": 0.2});
        let needed = job_at(&defect, 0.2, kerf());
        assert!((needed.clearance - (0.2 + 2.0 * tol)).abs() < 1e-12);
        assert!(needed.edge_clearance <= needed.clearance);
        assert_eq!(job_at(&defect, 0.19, kerf()).clearance, 0.2);
        // Tool paths keep sharing edges on such a sheet, uncompacted.
        assert_eq!(job(&defect, tool_paths()).clearance, 0.0);
        let bad: Request = serde_json::from_value(serde_json::json!({
            "parts": [{"id": "nope"}], "sheets": [{"width_mm": 1, "height_mm": 1}]}))
        .unwrap();
        assert!(
            bad.job(&library)
                .unwrap_err()
                .to_string()
                .contains("unknown part id")
        );
    }
}
