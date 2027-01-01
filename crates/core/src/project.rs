//! The user-facing job description shared by the CLI, MCP server and browser:
//! a library of imported parts with exact curves, and a request naming the
//! parts, quantities, sheets and spacing. Polygon jobs for the solver and the
//! independent checker are derived from it; exports use the exact curves.
use std::collections::HashMap;

use anyhow::{Context, Result, ensure};
use nestbolt_validator::{
    Units,
    job::{Job, Margins, Mode, Part, Rotations, Stock},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::curves::Contour;
use crate::export::Outline;
use crate::import::{Import, Options as ImportOptions, import_dxf, import_svg};

mod anchor;
mod cutting;
mod outcome;
mod shorthand;

pub use outcome::{outcome, outcome_as_cut, same_sheets, same_sheets_note};
pub use shorthand::read_request;
mod keep;
mod lightburn;
pub use anchor::{AnchorMove, AnchorReason, PlacementAnchor};
#[cfg(not(target_family = "wasm"))]
pub use cutting::limit_threads;
pub use cutting::{CuttingReport, PreparedRequest, lead_time_note};
mod sheet;
pub use lightburn::{ExportFile, LightBurnProject, SheetExport};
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
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct FileImportReport {
    pub file: String,
    pub report: crate::import::ImportReport,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LibraryPart {
    pub id: String,
    /// Source file and element, layer or block.
    pub source: String,
    /// The text that names the part in a DXF drawing, such as "SHELF": the one on
    /// it, or the closest one beside it. In an SVG, the label of its outline or
    /// the name of a group that holds this part only. A guess, for people to go by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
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

/// The files' lines about undefined layers; many files get one line together.
fn undefined_lines(files: Vec<(String, String)>) -> Vec<String> {
    if files.len() < 3 {
        let line = |(name, warning)| format!("{name}: {warning}");
        return files.into_iter().map(line).collect();
    }
    let names: Vec<_> = files
        .iter()
        .take(8)
        .map(|(name, _)| name.as_str())
        .collect();
    let more = match files.len() - names.len() {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    vec![format!(
        "{} files use layers that they do not define ({}{more}): default colour and visibility are assumed. \
         This matters only for a selection by colour or for hidden layers",
        files.len(),
        names.join(", ")
    )]
}

/// A source is `<file>#<element, or layer:entity>`, and both sides can hold a `#`
/// of their own (`plate #2.dxf`, a layer `PL#10`): the longest of `files` that
/// fits is the file. Without one, the first `#` parts them.
fn split_source<'a>(
    files: impl Iterator<Item = &'a String>,
    source: &'a str,
) -> Option<(&'a str, &'a str)> {
    files
        .filter_map(|file| {
            let element = source.strip_prefix(file.as_str())?.strip_prefix('#')?;
            Some((file.as_str(), element))
        })
        .max_by_key(|(file, _)| file.len())
        .or_else(|| source.split_once('#'))
}

/// A line of text as single strokes with capitals 1 high, from its left end at
/// 0,0 (Y up), and its width. None if a character has no strokes.
pub fn lettering(text: &str) -> Option<(Vec<Vec<[f64; 2]>>, f64)> {
    crate::import::engraving::lettering(text)
}

impl Library {
    /// The drawing that a part or a sheet outline comes from, and its element,
    /// layer or block there, from its `source`.
    pub fn drawing_and_element<'a>(&'a self, source: &'a str) -> Option<(&'a str, &'a str)> {
        let project = self.lightburn.iter().map(|project| &project.file);
        split_source(self.imports.iter().map(|f| &f.file).chain(project), source)
    }

    /// The sheet outline that a part repeats: a drawing of a leftover alone
    /// gives both, and its outline is stock, not something to cut out.
    pub fn same_as_sheet(&self, part: &LibraryPart) -> Option<&SheetOutline> {
        let file = |source| self.drawing_and_element(source).map(|(file, _)| file);
        let [x0, y0, x1, y1] = part.bounds_mm;
        self.sheet_outlines.iter().find(|s| {
            let area: f64 = s.outline_mm.iter().map(crate::curves::polygon_area).sum();
            file(&s.source) == file(&part.source)
                && (s.width_mm - (x1 - x0)).abs() < 0.01
                && (s.height_mm - (y1 - y0)).abs() < 0.01
                && (area - part.area_mm2).abs() <= 1e-4 * part.area_mm2
        })
    }

    /// The parts to cut out: a drawing of a sheet gives a part too, but it is
    /// stock, unless the library holds nothing else.
    fn to_cut(&self) -> impl Iterator<Item = &LibraryPart> {
        let only_sheets = (self.parts.iter()).all(|p| self.same_as_sheet(p).is_some());
        (self.parts.iter()).filter(move |p| only_sheets || self.same_as_sheet(p).is_none())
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

    /// Whether a part has engraving on a layer of this name, in any case.
    fn engraves_on(&self, name: &str) -> bool {
        let elements = (self.parts.iter())
            .flat_map(|p| &p.artwork)
            .flat_map(|a| &a.elements);
        let mut layers = elements.filter_map(|e| e.layer.as_deref());
        layers.any(|l| l.eq_ignore_ascii_case(name))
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
            .filter_map(|line| line.points(0.05))
            .collect()
    }

    /// Whether a requested part has a spline or an elliptical arc in its outline
    /// or engraving, which some cutting software cannot read from a DXF.
    pub fn has_free_curves(&self, request: &Request) -> bool {
        use crate::import::engraving::{Mark, mark};
        let free = |c: &Contour| !c.segments.iter().all(crate::curves::Segment::is_plain);
        let used = |p: &&LibraryPart| {
            request.parts.is_empty() || request.parts.iter().any(|r| r.id == p.id)
        };
        self.parts.iter().filter(used).any(|p| {
            let marks = p.artwork.iter().flat_map(|a| &a.elements);
            free(&p.outer)
                || p.holes.iter().any(free)
                || marks
                    .filter_map(|e| mark(e).ok().flatten())
                    .any(|e| match e.mark {
                        Mark::Lines(lines) => lines.iter().any(free),
                        Mark::Text { .. } => false,
                    })
        })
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
        let used = |file: &str| {
            self.parts.iter().any(|part| {
                (self.drawing_and_element(&part.source)).is_some_and(|(f, _)| f == file)
                    && request.parts.iter().any(|p| p.id == part.id)
            })
        };
        (self.imports.iter().filter(guessed))
            .map(|f| f.file.clone())
            .filter(|file| used(file))
            .collect()
    }

    /// The parts that the request does not name, so that no copy of them is
    /// nested. A drawing of a sheet is not a part to nest, and a request
    /// without parts asks for all of them.
    pub fn left_out(&self, request: &Request) -> Vec<String> {
        let named = |id: &str| {
            request.parts.iter().any(|p| p.id == id)
                || (request.sheets.iter()).any(|s| s.from_import.as_deref() == Some(id))
        };
        self.to_cut()
            .filter(|p| !request.parts.is_empty() && !named(&p.id))
            .map(|p| p.id.clone())
            .collect()
    }

    /// `left_out` in words, for a summary, with the drawing of each part.
    pub fn left_out_note(&self, ids: &[String]) -> String {
        let shown = ids.iter().take(10).map(|id| {
            let part = self.parts.iter().find(|p| p.id == *id);
            match part.and_then(|p| self.drawing_and_element(&p.source)) {
                Some((file, _)) => format!("{id} ({file})"),
                None => id.clone(),
            }
        });
        let shown = shown.collect::<Vec<_>>().join(", ");
        match ids.len() {
            0 => String::new(),
            1..=10 => format!(" LEFT OUT, since no copies were asked for: {shown}."),
            n => format!(
                " LEFT OUT, since no copies were asked for: {shown} and {} more.",
                n - 10
            ),
        }
    }

    /// The drawings with parts that the import skipped, since an outline crosses
    /// or touches itself. No library holds such a part, so no request names it.
    pub fn skipped_at_import(&self) -> Vec<SkippedParts> {
        let crosses = |e: &&_| matches!(e, crate::import::ImportEntry::OutlineCrosses { .. });
        (self.imports.iter())
            .map(|f| SkippedParts {
                file: f.file.clone(),
                parts: f.report.entries.iter().filter(crosses).count(),
            })
            .filter(|skipped| skipped.parts > 0)
            .collect()
    }

    /// The drawings that use a block or a symbol which they do not define, with
    /// each name once. The import cannot know whether it held parts.
    pub fn undefined_blocks(&self) -> Vec<UndefinedBlocks> {
        use crate::import::ImportEntry::{UnknownBlock, UnresolvedUse};
        (self.imports.iter())
            .map(|f| {
                let mut names: Vec<String> = vec![];
                for entry in &f.report.entries {
                    let name = match entry {
                        UnknownBlock { block, .. } => block,
                        UnresolvedUse { href, .. } => href,
                        _ => continue,
                    };
                    // A reference can be a file by itself, `data:image/svg+xml;base64,...`.
                    let name = match name.trim() {
                        url if url.starts_with("data:") => url.split(',').next().unwrap_or(url),
                        name => name,
                    };
                    let name = name.to_owned();
                    if !name.is_empty() && !names.contains(&name) {
                        names.push(name);
                    }
                }
                UndefinedBlocks {
                    file: f.file.clone(),
                    names,
                }
            })
            .filter(|undefined| !undefined.names.is_empty())
            .collect()
    }

    /// A sheet by its id in `sheet_outlines`, or a part whose drawing is the sheet.
    fn sheet_outline(&self, id: &str) -> Result<SheetOutline> {
        if let Some(outline) = self.sheet_outlines.iter().find(|o| o.id == id) {
            return Ok(outline.clone());
        }
        let part = self.parts.iter().find(|p| p.id == id).with_context(|| {
            format!(
                "unknown sheet outline {id:?}; use an id from sheet_outlines, or the part id of a \
                 drawing that is the sheet itself"
            )
        })?;
        ensure!(
            self.lightburn.is_none(),
            "sheet {id}: a part of a LightBurn project cannot be a sheet"
        );
        SheetOutline::of_part(part, id.to_owned(), self.tolerance)
            .with_context(|| format!("sheet {id}"))
    }

    /// Score and engraving lines of one copy of a part, in mm. Live text has none.
    pub fn mark_length(&self, part_id: &str) -> f64 {
        let parts = self.parts.iter().filter(|p| p.id == part_id);
        parts
            .flat_map(|p| p.artwork.iter().flat_map(|a| &a.elements))
            .filter(|e| e.layer.is_some())
            .map(crate::import::engraving::length)
            .sum()
    }

    /// What the DXF files of a layout engrave, and what they leave out. Sheets
    /// of `request` that are already cut have no files.
    pub fn engraving(
        &self,
        request: &Request,
        layout: &nestbolt_validator::job::Layout,
    ) -> Option<EngravingReport> {
        use crate::import::engraving::{dxf_layer, layer_colors, layer_names, length};
        if self.lightburn.is_some() {
            return None;
        }
        // As the exports do: by the parts of this order.
        let ordered = |p: &&LibraryPart| {
            request.parts.is_empty() || request.parts.iter().any(|r| r.id == p.id)
        };
        let parts = || self.parts.iter().filter(ordered);
        let artworks = || parts().filter_map(|p| p.artwork.as_ref());
        let (colors, names) = (layer_colors(artworks()), layer_names(artworks()));
        let mut layers = std::collections::BTreeMap::<String, EngravingLayer>::new();
        let mut svg_only_copies = 0;
        for part in parts() {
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
                            layer: names[&key].clone(),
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

    /// Import SVG and DXF files; part ids are `<file stem>-<n>`.
    pub fn import(files: &[(String, String)], options: &ImportOptions) -> Result<Self> {
        Self::read(files, options, true)
    }

    fn read(
        files: &[(String, String)],
        options: &ImportOptions,
        discover_sheets: bool,
    ) -> Result<Self> {
        if files.iter().any(|(name, _)| lightburn::is_project(name)) {
            ensure!(
                files.len() == 1,
                "open one LightBurn project at a time; its layer settings cannot be combined with another drawing"
            );
            return Self::import_lightburn(&files[0].0, &files[0].1, options);
        }
        let mut parts = vec![];
        let mut warnings = vec![];
        // Common and rarely important, so these follow every other message.
        let mut minor = vec![];
        let mut imports = vec![];
        let mut sheet_outlines = vec![];
        let chosen = own_layers(files, options);
        let wanted = options.layers.as_deref().unwrap_or_default();
        for ((name, text), options) in files.iter().zip(&chosen) {
            let lower = name.to_ascii_lowercase();
            let mut import: Import = if lower.ends_with(".svg") {
                import_svg(text, options)
            } else if lower.ends_with(".dxf") {
                import_dxf(text, options)
            } else {
                anyhow::bail!("{name}: only .svg and .dxf files can be imported")
            }
            .with_context(|| format!("cannot import {name}"))?;
            // Low-level imports retain partial geometry for inspection. A
            // nesting library must not silently omit selected cutting paths.
            if !import.report.open_contours.is_empty() {
                let details = import.report.open_contours.iter().take(4).map(|path| {
                    let fix = path.suggested_close_gaps_mm.map_or_else(
                        || "join these endpoints in the source drawing (automatic repair is limited to 1 mm)".to_owned(),
                        |limit| format!("enable Close gaps up to {limit:.6} mm"),
                    );
                    format!("{}: open path from ({:.6}, {:.6}) to ({:.6}, {:.6}); end gap {:.6} mm; {fix}",
                        path.source, path.start_mm[0], path.start_mm[1], path.end_mm[0], path.end_mm[1], path.end_gap_mm)
                }).collect::<Vec<_>>().join("; ");
                anyhow::bail!(
                    "cannot import {name}: {} selected contour(s) remain open; no partial library was created. {details}. If these are score or construction paths, exclude their layer/colour and import again",
                    import.report.open_contours.len()
                );
            }
            let stem = std::path::Path::new(name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("part")
                .to_owned();
            if discover_sheets {
                let layers = options.sheet_layers.clone().unwrap_or_else(|| {
                    import
                        .report
                        .layers
                        .iter()
                        .filter(|l| l.name.eq_ignore_ascii_case("SHEET") && l.geometry_entities > 0)
                        .map(|l| l.name.clone())
                        .collect()
                });
                if !layers.is_empty() {
                    let selected = ImportOptions {
                        layers: Some(layers),
                        colors: None,
                        sheet_layers: None,
                        engrave_layers: None,
                        ..options.clone()
                    };
                    match SheetImport::read(name, text, &selected) {
                        Ok(sheets) => {
                            warnings.push(format!("{name}: sheet_outline_available: {} stock outline(s) can be used as sheets; cut selection is unchanged", sheets.outlines.len()));
                            sheet_outlines.extend(sheets.outlines);
                        }
                        Err(error) if options.sheet_layers.is_some() => return Err(error),
                        Err(error) => warnings.push(format!(
                            "{name}: SHEET outline could not be used as stock: {error:#}"
                        )),
                    }
                }
            }
            // Its parts get these ids below.
            for id in import
                .report
                .outlines_around_parts
                .iter_mut()
                .flat_map(|a| &mut a.parts)
            {
                *id = id.replacen("part", &stem, 1);
            }
            let (own, undefined) = undefined_layers(import.warnings, &import.report.entries);
            warnings.extend(own.into_iter().map(|w| format!("{name}: {w}")));
            if discover_sheets {
                warnings.extend((import.report.notes().iter()).map(|w| format!("{name}: {w}")));
            }
            let used = options.layers.as_deref().unwrap_or_default();
            let missing: Vec<_> = wanted.iter().filter(|l| !used.contains(l)).collect();
            if !missing.is_empty() {
                warnings.push(format!(
                    "{name}: has no layer {missing:?}; its cut outlines are from {used:?} only"
                ));
            }
            minor.extend(undefined.map(|w| (name.clone(), w)));
            imports.push(FileImportReport {
                file: name.clone(),
                report: import.report,
            });
            for (i, p) in import.parts.into_iter().enumerate() {
                parts.push(LibraryPart {
                    id: format!("{stem}-{}", i + 1),
                    source: format!("{name}#{}", p.source),
                    label: p.label,
                    outer: p.outer,
                    holes: p.holes,
                    polygon: p.polygon,
                    components: vec![],
                    area_mm2: p.area,
                    bounds_mm: p.bounds,
                    artwork: p.artwork,
                });
            }
        }
        let mut artworks: Vec<_> = parts
            .iter_mut()
            .filter_map(|p| {
                let files = imports.iter().map(|f| &f.file);
                let dxf = split_source(files, &p.source)
                    .is_some_and(|(file, _)| file.to_ascii_lowercase().ends_with(".dxf"));
                p.artwork.as_mut().map(|a| (a, dxf))
            })
            .collect();
        crate::import::engraving::separate(options, &mut artworks);
        for id in options.mirrored_copies.iter().flatten() {
            let at = parts.iter().position(|p| p.id == *id).with_context(|| {
                let known: Vec<_> = parts.iter().take(20).map(|p| p.id.as_str()).collect();
                format!(
                    "mirrored_copies: unknown part id {id:?}; these files have: {}",
                    known.join(", ")
                )
            })?;
            let copy = parts[at].mirrored()?;
            // Beside its original, unless that was already copied: then the ids clash below.
            parts.insert(at + 1, copy);
        }
        // A layer of one file need not be in the others, but a misspelt one is in none.
        let layers = || imports.iter().flat_map(|f| &f.report.layers);
        let colors = || imports.iter().flat_map(|f| &f.report.colors);
        for name in options.engrave_layers.iter().flatten() {
            use crate::import::engraving::{AROUND_HOLES, OPEN, TEXT, names_color};
            ensure!(
                layers().any(|l| l.name.to_lowercase() == name.to_lowercase())
                    || colors().any(|c| names_color(name, &c.name))
                    || [TEXT, OPEN, AROUND_HOLES]
                        .iter()
                        .any(|word| name.eq_ignore_ascii_case(word)),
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
        let mut seen = std::collections::HashSet::new();
        ensure!(
            parts.iter().all(|p| seen.insert(p.id.clone())),
            "two parts have the same id; rename a file if two share a name, and name each part once in mirrored_copies"
        );
        Ok(Self {
            version: 1,
            tolerance: options.tolerance,
            parts,
            warnings: [warnings, undefined_lines(minor)].concat(),
            imports,
            sheet_outlines,
            lightburn: None,
        })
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
            label: Option<String>,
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
            label: f.label,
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
            label: (self.label.as_ref()).map(|label| format!("{label} (mirrored)")),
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
    pub work_version: String,
    /// Copies placed inside the holes of other parts.
    pub parts_in_holes: u32,
    /// Why the fixed-sheet search did not apply; the general search ran instead.
    pub unsupported: Option<String>,
    /// Exported sheets, relative to the report's directory.
    pub files: Vec<String>,
    pub validation: nestbolt_validator::job::Report,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub common_line: Option<Vec<crate::common_line::Report>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lead_in: Option<crate::lead_in::LayoutPlan>,
    /// The cut that separates each sheet's leftover, when one was requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default)]
    pub offcut_lines: Option<Vec<crate::offcut_line::Line>>,
    /// The cuts that break up the scrap between the parts, when they were requested. The material
    /// figures in `validation` then count what is really left of the sheets, as with an offcut line.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default)]
    pub skeleton_cuts: Option<crate::skeleton_cuts::Plan>,
    /// Applied translations in layout sheet order, when a placement anchor was requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placement_anchor: Option<Vec<AnchorMove>>,
    /// Engraving layers of the DXF files, and what those files leave out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engraving: Option<EngravingReport>,
    /// Drawings that do not say how big they are, read at the default scale:
    /// their parts may have the wrong size.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(default)]
    pub guessed_sizes: Vec<String>,
    /// Parts of the library that the request does not name: no copy is nested.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(default)]
    pub left_out: Vec<String>,
    /// Parts that the drawings have and the library does not, since an outline
    /// crosses or touches itself: no copy is nested. The import says where.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(default)]
    pub skipped_at_import: Vec<SkippedParts>,
    /// Blocks and symbols that a drawing uses and does not define. What they
    /// held is not nested, and may have been parts.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(default)]
    pub undefined_blocks: Vec<UndefinedBlocks>,
}

/// The names of the blocks (DXF) or references (SVG) that a drawing lacks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct UndefinedBlocks {
    pub file: String,
    pub names: Vec<String>,
}

/// `NestReport::undefined_blocks` in words, for a summary.
pub fn undefined_blocks_note(undefined: &[UndefinedBlocks]) -> String {
    if undefined.is_empty() {
        return String::new();
    }
    let named = undefined
        .iter()
        .take(5)
        .map(|UndefinedBlocks { file, names }| {
            let short = |name: &String| match name.char_indices().nth(60) {
                Some((end, _)) => format!("\"{}…\"", &name[..end]),
                None => format!("\"{name}\""),
            };
            let shown: Vec<_> = names.iter().take(5).map(short).collect();
            let more = match names.len().saturating_sub(5) {
                0 => String::new(),
                n => format!(" and {n} more"),
            };
            format!("{}{more} in {file}", shown.join(", "))
        });
    let more = match undefined.len().saturating_sub(5) {
        0 => String::new(),
        n => format!("; and in {n} more drawings"),
    };
    format!(
        " CHECK FOR MISSING PARTS: a drawing uses blocks or symbols that it does not define, so nothing of them \
         is nested: {}{more}. If they hold parts, add them to the drawing and nest it again.",
        named.collect::<Vec<_>>().join("; ")
    )
}

/// How many parts of a drawing the import skipped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct SkippedParts {
    pub file: String,
    pub parts: usize,
}

/// `NestReport::skipped_at_import` in words, for a summary.
pub fn skipped_at_import_note(skipped: &[SkippedParts]) -> String {
    if skipped.is_empty() {
        return String::new();
    }
    let named = skipped.iter().take(10).map(|SkippedParts { file, parts }| {
        format!(
            "{parts} part{} of {file}",
            if *parts == 1 { "" } else { "s" }
        )
    });
    let more = match skipped.len().saturating_sub(10) {
        0 => String::new(),
        n => format!(" and parts of {n} more drawings"),
    };
    format!(
        " NOT IN THIS LAYOUT: {}{more}, skipped at import because an outline crosses or touches itself. \
         Correct the drawing and nest it again.",
        named.collect::<Vec<_>>().join(", ")
    )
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
    pub fn new(result: crate::sheets::SheetResult, time_budget_s: f64, files: Vec<String>) -> Self {
        Self {
            version: 1,
            algorithm: result.algorithm.to_owned(),
            seed: result.seed,
            searches: 1,
            time_budget_s,
            elapsed_s: result.elapsed_seconds,
            repeatable: result.repeatable,
            work_version: crate::clock::WORK_VERSION.to_owned(),
            parts_in_holes: result.riders,
            unsupported: result.unsupported,
            files,
            validation: result.validation,
            common_line: None,
            lead_in: None,
            offcut_lines: None,
            skeleton_cuts: None,
            placement_anchor: None,
            engraving: None,
            guessed_sizes: vec![],
            left_out: vec![],
            skipped_at_import: vec![],
            undefined_blocks: vec![],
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
    #[serde(default = "default_quantity")]
    pub quantity: u32,
    #[serde(default = "default_rotations")]
    pub rotations: Rotations,
    /// Allow mirrored placements. Refused for a part whose artwork has
    /// elements (scores, engraves, text), which would be written reversed.
    #[serde(default)]
    pub allow_mirror: bool,
    /// In mode `fill_priority`, a copy with a higher number goes before any
    /// number of copies with a lower one. Not used in the other modes.
    #[serde(default = "default_priority")]
    pub priority: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RequestSheet {
    pub id: Option<String>,
    /// An imported stock-outline id from Library.sheet_outlines, or the id of a
    /// part that is a drawing of the sheet, such as a leftover. Omit dimensions
    /// to use its measured size, or supply those same dimensions explicitly.
    #[serde(default)]
    pub from_import: Option<String>,
    #[serde(default)]
    pub width_mm: f64,
    #[serde(default)]
    pub height_mm: f64,
    /// Turn the drawn outline, from `from_import` or `outline_mm`, by 90, 180 or
    /// 270 degrees counterclockwise, for example to line up a leftover's grain
    /// with the other sheets. Width, height, margins and defects are those of the
    /// turned sheet. Releases up to v0.5.0 refuse this field as unknown.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub turn_degrees: u16,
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
    /// Parts to place; all library parts with default settings when empty.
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
    /// Add a cut that separates the unused part of each sheet, on layer OFFCUT of the
    /// SVG and DXF files. It changes no placement. Releases up to v0.7.0 refuse this
    /// field as unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offcut_line: Option<crate::offcut_line::Options>,
    /// Add straight cuts at even distances that break up the scrap between the parts, so
    /// that it can be lifted off in pieces, on layer SKELETON of the SVG and DXF files.
    /// They change no placement. Releases up to v0.7.0 refuse this field as unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skeleton_cuts: Option<crate::skeleton_cuts::Options>,
    /// Minimum gap between parts and the sheet edge or a defect.
    #[serde(default)]
    pub edge_spacing_mm: f64,
    #[serde(default = "default_mode")]
    pub mode: Mode,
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
    /// Write splines and elliptical arcs in DXF files as circular arcs and lines,
    /// within 0.01 mm of the drawing, for software that cannot read them. SVG files
    /// keep the drawn curves. Releases up to v0.5.0 refuse this field as unknown.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dxf_arcs: bool,
    /// Write DXF files in inches instead of millimetres, for software that does
    /// not read their unit. Everything else stays in mm. Releases up to v0.5.0
    /// refuse this field as unknown.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dxf_inches: bool,
}

fn default_mode() -> Mode {
    Mode::All
}

/// The options for each file. Drawings imported together may have their cut
/// lines on different layers: a file is asked only for those it has, as long as
/// it has one. A layer that no file has stays, to be refused.
fn own_layers(files: &[(String, String)], options: &ImportOptions) -> Vec<ImportOptions> {
    let mut own = vec![options.clone(); files.len()];
    let Some(layers) = options.layers.as_ref().filter(|l| l.len() > 1) else {
        return own;
    };
    let had: Vec<Vec<bool>> = (files.iter())
        .map(|(name, text)| {
            let report = if name.to_ascii_lowercase().ends_with(".svg") {
                crate::import::inspect_svg(text, options)
            } else {
                crate::import::inspect_dxf(text, options)
            };
            let has = |layer: &String| {
                (report.as_ref()).is_ok_and(|r| {
                    let same = |name: &str| name.to_lowercase() == layer.to_lowercase();
                    r.layers.iter().any(|l| same(&l.name))
                })
            };
            layers.iter().map(has).collect()
        })
        .collect();
    let somewhere = |i: usize| had.iter().any(|h| h[i]);
    for (options, had) in own.iter_mut().zip(&had).filter(|(_, h)| h.contains(&true)) {
        let kept = (layers.iter().enumerate()).filter(|(i, _)| had[*i] || !somewhere(*i));
        options.layers = Some(kept.map(|(_, layer)| layer.clone()).collect());
    }
    own
}

fn is_zero(value: &u16) -> bool {
    *value == 0
}

pub(crate) fn is_false(value: &bool) -> bool {
    !value
}

impl Request {
    /// The width of the cut that leads or common lines name, or 0.
    pub(crate) fn kerf_mm(&self) -> f64 {
        let lead = self.lead_in.map_or(0.0, |o| o.kerf_mm);
        lead.max(self.common_line.map_or(0.0, |o| o.kerf_mm))
    }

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
                " Already cut, so unchanged and without new cut files: {}{}. Earlier cut files of the other sheets are out \
                 of date, though new ones can have the same names.",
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
        if let Some(options) = self.offcut_line {
            options.validate()?;
            ensure!(
                library.lightburn.is_none() || self.lead_in.is_some(),
                "the offcut line goes into SVG and DXF files, and a LightBurn project is written as lbrn2; add the line in LightBurn"
            );
            ensure!(
                !library.engraves_on("offcut"),
                "exports write the offcut line on layer OFFCUT; rename the engraving layer of that name, or leave offcut_line out"
            );
        }
        if let Some(options) = self.skeleton_cuts {
            options.kerf(self.kerf_mm())?;
            ensure!(
                library.lightburn.is_none() || self.lead_in.is_some(),
                "skeleton cuts go into SVG and DXF files, and a LightBurn project is written as lbrn2; add them in LightBurn"
            );
            ensure!(
                !library.engraves_on("skeleton"),
                "exports write skeleton cuts on layer SKELETON; rename the engraving layer of that name, or leave skeleton_cuts out"
            );
        }
        ensure!(!self.sheets.is_empty(), "add at least one sheet size");
        ensure!(
            self.spacing_mm >= 0.0 && self.edge_spacing_mm >= 0.0,
            "spacing must be zero or positive"
        );
        let by_id: HashMap<&str, &LibraryPart> =
            library.parts.iter().map(|p| (p.id.as_str(), p)).collect();
        // Original project XML is authoritative for both solver geometry and
        // preserving exports, even when a library JSON has been edited.
        let lightburn_geometry = library.lightburn_geometry()?;
        let wanted: Vec<RequestPart> = if self.parts.is_empty() {
            library
                .to_cut()
                .filter(|p| {
                    let mut used = self.sheets.iter().filter_map(|s| s.from_import.as_ref());
                    !used.any(|id| *id == p.id)
                })
                .map(|p| RequestPart {
                    id: p.id.clone(),
                    quantity: 1,
                    rotations: default_rotations(),
                    allow_mirror: false,
                    priority: 1.0,
                })
                .collect()
        } else {
            self.parts.clone()
        };
        let mut parts = vec![];
        let mut outlines = HashMap::new();
        for w in &wanted {
            let p = by_id.get(w.id.as_str()).with_context(|| {
                let known: Vec<String> = library
                    .parts
                    .iter()
                    .take(20)
                    .map(|p| match library.drawing_and_element(&p.source) {
                        Some((_, name)) => format!("{} ({name})", p.id),
                        None => p.id.clone(),
                    })
                    .collect();
                let more = library.parts.len().saturating_sub(known.len());
                format!(
                    "unknown part id {:?}; use one returned by import_parts: {}{}",
                    w.id,
                    known.join(", "),
                    if more > 0 {
                        format!(" and {more} more")
                    } else {
                        String::new()
                    }
                )
            })?;
            ensure!(
                w.quantity >= 1,
                "part {} needs a quantity of at least 1",
                w.id
            );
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
                    let imported = library.sheet_outline(id)?;
                    let (outline, width, height) = sheet::turned(&imported.outline_mm, imported.width_mm, imported.height_mm, s.turn_degrees)?;
                    ensure!(s.outline_mm.is_empty() && s.outline_tolerance_mm == 0.0,
                        "sheet {id}: use from_import or an explicit outline, not both");
                    ensure!((s.width_mm == 0.0 || s.width_mm == width)
                        && (s.height_mm == 0.0 || s.height_mm == height),
                        "sheet {id}: omit width_mm/height_mm or use the imported dimensions; imported outlines are not rescaled");
                    (width, height, outline, imported.tolerance_mm)
                } else {
                    {
                        // An outline alone gives the size of the rectangle around it.
                        ensure!(s.turn_degrees == 0 || !s.outline_mm.is_empty(),
                            "sheet {}: turn_degrees is for a drawn sheet; for a plain one, swap width_mm and height_mm", i + 1);
                        let far = |axis: usize| s.outline_mm.iter().flat_map(|p| &p.outer).map(|p| p[axis]).fold(0.0, f64::max);
                        let or = |given: f64, axis| if given == 0.0 { far(axis) } else { given };
                        let (mut size, mut outline) = ([or(s.width_mm, 0), or(s.height_mm, 1)], s.outline_mm.clone());
                        if s.turn_degrees != 0 {
                            // A given size is the turned sheet's; the drawing's own is needed to turn it.
                            let quarter = usize::from(s.turn_degrees % 180 != 0);
                            let drawn = [or([s.width_mm, s.height_mm][quarter], 0), or([s.height_mm, s.width_mm][quarter], 1)];
                            let (turned, width, height) = sheet::turned(&outline, drawn[0], drawn[1], s.turn_degrees)?;
                            (size, outline) = ([width, height], turned);
                        }
                        (size[0], size[1], outline, s.outline_tolerance_mm)
                    }
                };
                ensure!(tolerance.is_finite() && (0.0..=1.0).contains(&tolerance),
                    "sheet outline tolerance must be between 0 and 1 mm");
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
