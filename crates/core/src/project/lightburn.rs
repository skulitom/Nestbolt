//! Shared LightBurn import and preserving export for native and WASM surfaces.
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result, ensure};
use nestbolt_validator::{Polygon, job::Layout};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{CuttingReport, ImportOptions, Library, LibraryPart, PreparedRequest, Request};
use crate::{
    export::Outline,
    lightburn::{Document, Layer, UnitPlacement},
};

mod cutting;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LightBurnProject {
    pub file: String,
    /// Complete original XML, including editable text and embedded image data.
    pub xml: String,
    /// Unit index -> library part id. Requests choose quantities and rotations.
    pub unit_ids: Vec<String>,
    pub layers: Vec<Layer>,
    pub fixed_top_level: usize,
    pub mirror_x: bool,
    pub mirror_y: bool,
}

impl LightBurnProject {
    /// Bounded metadata for native tool replies; embedded XML stays in the library.
    pub fn summary(&self) -> serde_json::Value {
        serde_json::json!({"file":self.file,"unit_count":self.unit_ids.len(),
            "layers":self.layers.iter().take(200).collect::<Vec<_>>(),
            "layer_count":self.layers.len(),"layers_truncated":self.layers.len()>200,
            "fixed_top_level":self.fixed_top_level,
            "mirror_x":self.mirror_x,"mirror_y":self.mirror_y})
    }
}

#[derive(Debug)]
pub struct ExportFile {
    pub name: String,
    pub text: String,
}

/// What an export needs: its own, or what a search in this process just used.
enum Held<'a, T> {
    Own(Box<T>),
    Lent(&'a T),
}

impl<T> std::ops::Deref for Held<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        match self {
            Self::Own(own) => own,
            Self::Lent(lent) => lent,
        }
    }
}

/// One checked board, with the exact inputs that passed the check. A browser
/// worker owns these for the duration of a ZIP or folder check. Native callers
/// can borrow the same inputs without cloning the layout or a LightBurn file.
pub struct SheetExport<'a> {
    library: Cow<'a, Library>,
    layout: Cow<'a, Layout>,
    prepared: Held<'a, PreparedRequest>,
    report: Held<'a, CuttingReport>,
    options: crate::export::Options,
}

impl<'a> SheetExport<'a> {
    fn prepare(
        library: Cow<'a, Library>,
        request: &Request,
        layout: Cow<'a, Layout>,
    ) -> Result<Self> {
        let prepared = request.prepare(&library)?;
        let report = prepared.report(&layout)?;
        let (prepared, report) = (Held::Own(prepared.into()), Held::Own(report.into()));
        Self::checked(library, request, layout, prepared, report)
    }

    fn checked(
        library: Cow<'a, Library>,
        request: &Request,
        layout: Cow<'a, Layout>,
        prepared: Held<'a, PreparedRequest>,
        report: Held<'a, CuttingReport>,
    ) -> Result<Self> {
        ensure!(
            report.validation.valid,
            "layout failed independent validation: {:?}",
            report.validation.violations
        );
        ensure!(
            report.layout == *layout,
            "the cutting report is of another layout"
        );
        Ok(Self {
            library,
            layout,
            prepared,
            report,
            options: crate::export::Options {
                dxf_arcs: request.dxf_arcs,
                dxf_inches: request.dxf_inches,
                ..Default::default()
            },
        })
    }

    /// Render one file at a time. Neither the layout nor the checked source
    /// can be replaced between files. The sheet outline setting only affects
    /// the output layer, so it can differ between a project and its sidecars.
    pub fn sheet(
        &self,
        sheet_id: &str,
        format: &str,
        sheet_outline: Option<bool>,
    ) -> Result<String> {
        let review = self.report.review(&self.layout, sheet_id)?;
        self.render(sheet_id, format, sheet_outline, &review)
    }

    fn render(
        &self,
        sheet_id: &str,
        format: &str,
        sheet_outline: Option<bool>,
        review: &crate::export::ReviewPaths,
    ) -> Result<String> {
        let (job, outlines) = (&self.prepared.job, &self.prepared.outlines);
        let options = crate::export::Options {
            sheet_outline: sheet_outline.unwrap_or(format == "lbrn2"),
            ..self.options
        };
        let editable = self.library.lightburn.is_some();
        match format {
            "lbrn2" if editable => self.write_lightburn(sheet_id, options.sheet_outline),
            "svg" if !editable || self.report.lead_in.is_some() => {
                crate::export::svg_with_review_paths(
                    job,
                    &self.layout,
                    sheet_id,
                    outlines,
                    options,
                    review,
                )
            }
            "dxf" if !editable || self.report.lead_in.is_some() => {
                crate::export::dxf_with_review_paths(
                    job,
                    &self.layout,
                    sheet_id,
                    outlines,
                    options,
                    review,
                )
            }
            _ if editable => anyhow::bail!(
                "export this LightBurn project as lbrn2 to retain its text, images and layer settings"
            ),
            "lbrn2" => anyhow::bail!("lbrn2 export requires an imported LightBurn project"),
            _ => anyhow::bail!("format must be svg, dxf or lbrn2"),
        }
    }
}

pub(super) fn is_project(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".lbrn2") || name.ends_with(".lbrn")
}

impl Library {
    /// Check a complete board now, then produce individual files on demand.
    pub fn into_sheet_export(
        self,
        request: &Request,
        layout: Layout,
    ) -> Result<SheetExport<'static>> {
        SheetExport::prepare(Cow::Owned(self), request, Cow::Owned(layout))
    }

    /// Prepare every export before any surface writes files. An explicit format
    /// selects one; otherwise use the source format's preserving default.
    pub fn export_files(
        &self,
        request: &Request,
        layout: &Layout,
        format: Option<&str>,
        sheet_outline: Option<bool>,
    ) -> Result<Vec<ExportFile>> {
        let checked = SheetExport::prepare(Cow::Borrowed(self), request, Cow::Borrowed(layout))?;
        self.files(request, &checked, format, sheet_outline)
    }

    /// The same files right after a search, from the check that `optimize` made
    /// of its layout: the leads of a large order take a while to check.
    pub fn export_nested(
        &self,
        request: &Request,
        (prepared, layout, report): (&PreparedRequest, &Layout, &CuttingReport),
        format: Option<&str>,
        sheet_outline: Option<bool>,
    ) -> Result<Vec<ExportFile>> {
        let checked = SheetExport::checked(
            Cow::Borrowed(self),
            request,
            Cow::Borrowed(layout),
            Held::Lent(prepared),
            Held::Lent(report),
        )?;
        self.files(request, &checked, format, sheet_outline)
    }

    fn files(
        &self,
        request: &Request,
        checked: &SheetExport,
        format: Option<&str>,
        sheet_outline: Option<bool>,
    ) -> Result<Vec<ExportFile>> {
        let layout = checked.layout.as_ref();
        let sidecars = self.lightburn.is_some() && request.lead_in.is_some();
        let formats = match (self.lightburn.is_some(), format) {
            (true, None) if sidecars => vec!["lbrn2", "svg", "dxf"],
            (true, Some("svg")) if sidecars => vec!["svg"],
            (true, Some("dxf")) if sidecars => vec!["dxf"],
            (true, None | Some("lbrn2")) => vec!["lbrn2"],
            (true, _) => anyhow::bail!(
                "export this LightBurn project as lbrn2 to retain its text, images and layer settings"
            ),
            (false, None) => vec!["svg", "dxf"],
            (false, Some("svg")) => vec!["svg"],
            (false, Some("dxf")) => vec!["dxf"],
            (false, Some("lbrn2")) => {
                anyhow::bail!("lbrn2 export requires an imported LightBurn project")
            }
            _ => anyhow::bail!("format must be svg, dxf or lbrn2"),
        };
        let mut files = vec![];
        // A second file for a sheet that is already cut would invite cutting it twice.
        let cut = |id: &String| request.cut_sheets.contains(id);
        for sheet in layout.sheets.iter().filter(|s| !cut(&s.id)) {
            let review = checked.report.review(layout, &sheet.id)?;
            for format in &formats {
                let cut_name = |extension| {
                    if sidecars {
                        self.lightburn_filename(layout, &sheet.id).map(|name| {
                            format!("{}-cuts.{extension}", name.trim_end_matches(".lbrn2"))
                        })
                    } else {
                        Ok(format!("{}.{extension}", sheet.id))
                    }
                };
                let name = match *format {
                    "lbrn2" => self.lightburn_filename(layout, &sheet.id)?,
                    extension => cut_name(extension)?,
                };
                ensure!(
                    !name.contains(['/', '\\']) && name != "." && name != "..",
                    "sheet id cannot contain a path separator"
                );
                // Ids from elsewhere, such as `a:1` and `a*1`, can make one name. Nothing is written then.
                ensure!(
                    files.iter().all(|f: &ExportFile| f.name != name),
                    "two sheets would be saved as {name}; give them other ids, without signs that a file name cannot have"
                );
                let text = checked.render(&sheet.id, format, sheet_outline, &review)?;
                files.push(ExportFile { name, text });
            }
        }
        Ok(files)
    }

    pub(super) fn import_lightburn(
        name: &str,
        text: &str,
        options: &ImportOptions,
    ) -> Result<Self> {
        ensure!(
            options.layers.is_none()
                && options.colors.is_none()
                && options.close_gaps_mm.is_none()
                && options.sheet_layers.is_none()
                && options.engrave_layers.is_none()
                && options.mirrored_copies.is_none(),
            "LightBurn imports preserve project layers and geometry; clear the SVG/DXF layer, colour, gap, sheet, engraving layer and mirrored copy overrides"
        );
        let document = Document::read(text, options.tolerance)
            .with_context(|| format!("cannot import {name}"))?;
        let nesting = document.nesting_units(options.tolerance)?;
        ensure!(
            !nesting.units.is_empty(),
            "{name}: no movable nesting units; enable output for a cutting layer or choose a project with movable shapes"
        );
        let stem = std::path::Path::new(name)
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("project");
        let mut parts = Vec::with_capacity(nesting.units.len());
        for unit in &nesting.units {
            let polygon = unit
                .geometry
                .first()
                .context("LightBurn unit has no collision outline")?
                .clone();
            let outline = Outline::from_polygon(&polygon);
            parts.push(LibraryPart {
                label: None,
                id: format!("{stem}-unit-{}", unit.id + 1),
                source: format!("{name}#unit-{}", unit.id + 1),
                // These display footprints do not replace the source curves.
                // LightBurn exports always use the retained original XML.
                outer: outline.outer,
                holes: outline.holes,
                polygon,
                components: unit.geometry.clone(),
                area_mm2: unit.area_mm2,
                bounds_mm: unit.bounds_mm,
                artwork: None,
            });
        }
        let mut warnings = nesting.warnings.clone();
        if !nesting.fixed.is_empty() {
            warnings.push(format!("{} top-level Tool/output-off shapes stay at their original positions in every exported sheet", nesting.fixed.len()));
        }
        if document.scene.layers.iter().any(|l| l.kerf_mm != 0.0) {
            warnings.push("LightBurn layer kerf values are preserved and reported; spacing is not changed automatically".into());
        }
        Ok(Self {
            version: 1,
            tolerance: options.tolerance,
            lightburn: Some(LightBurnProject {
                file: name.into(),
                xml: text.into(),
                unit_ids: parts.iter().map(|p| p.id.clone()).collect(),
                layers: document.scene.layers.clone(),
                fixed_top_level: nesting.fixed.len(),
                mirror_x: document.scene.mirror_x,
                mirror_y: document.scene.mirror_y,
            }),
            parts,
            warnings,
            imports: vec![],
            sheet_outlines: vec![],
        })
    }

    pub(super) fn lightburn_geometry(&self) -> Result<Option<HashMap<String, Vec<Polygon>>>> {
        let Some(project) = &self.lightburn else {
            ensure!(
                self.parts.iter().all(|p| p.components.is_empty()),
                "multi-component library parts require their original LightBurn project; re-import the source file"
            );
            return Ok(None);
        };
        let document = Document::read(&project.xml, self.tolerance)?;
        let nesting = document.nesting_units(self.tolerance)?;
        let ids: HashSet<_> = project.unit_ids.iter().collect();
        ensure!(
            ids.len() == nesting.units.len()
                && project.unit_ids.len() == nesting.units.len()
                && self.parts.len() == nesting.units.len()
                && self
                    .parts
                    .iter()
                    .map(|p| &p.id)
                    .collect::<HashSet<_>>()
                    .len()
                    == ids.len()
                && self.parts.iter().all(|p| ids.contains(&p.id)),
            "LightBurn unit mapping differs from the source project; re-import it"
        );
        Ok(Some(
            nesting
                .units
                .into_iter()
                .map(|u| (project.unit_ids[u.id].clone(), u.geometry))
                .collect(),
        ))
    }

    /// A sheet's file: the source's name and the sheet's id, which stays with the sheet when others are cut, added or
    /// gone. Up to v0.7.0 the files counted the sheets, `name-sheet-1` for `sheet-0`. The `_` tells these names apart, so
    /// that no sheet gets the name of a file that was cut then. The name keeps the letters and marks of every script:
    /// only ASCII signs, spaces, control and invisible characters become dashes. `exportFilename` of the browser app
    /// gives the same.
    pub fn lightburn_filename(&self, layout: &Layout, sheet_id: &str) -> Result<String> {
        let project = self
            .lightburn
            .as_ref()
            .context("this library has no LightBurn project")?;
        ensure!(
            layout.sheets.iter().any(|s| s.id == sheet_id),
            "unknown sheet"
        );
        let stem = std::path::Path::new(&project.file)
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("project");
        // A layout from elsewhere can have ids with signs that a file name cannot.
        let safe = |name: &str| -> String {
            let sign = |c: char| c.is_ascii() && !c.is_ascii_alphanumeric() && c != '-' && c != '_';
            // Browsers change these in the name of a download, and some of them turn letters around.
            let unseen = |c| matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
            name.chars()
                .map(|c| {
                    if sign(c) || unseen(c) || c.is_whitespace() || c.is_control() {
                        '-'
                    } else {
                        c
                    }
                })
                .collect()
        };
        Ok(format!("{}_{}.lbrn2", safe(stem), safe(sheet_id)))
    }

    /// Export one independently valid sheet without discarding project content.
    /// None uses the format default: outline on for LightBurn, off for SVG/DXF.
    pub fn export_sheet(
        &self,
        request: &Request,
        layout: &Layout,
        sheet_id: &str,
        format: &str,
        sheet_outline: Option<bool>,
    ) -> Result<String> {
        SheetExport::prepare(Cow::Borrowed(self), request, Cow::Borrowed(layout))?.sheet(
            sheet_id,
            format,
            sheet_outline,
        )
    }
}

impl SheetExport<'_> {
    fn write_lightburn(&self, sheet_id: &str, outline: bool) -> Result<String> {
        let layout = &self.layout;
        let project = self
            .library
            .lightburn
            .as_ref()
            .context("missing LightBurn source")?;
        let sheet = layout
            .sheets
            .iter()
            .find(|s| s.id == sheet_id)
            .context("unknown sheet")?;
        let stock = self
            .prepared
            .job
            .stocks
            .iter()
            .find(|s| s.id == sheet.stock_id)
            .context("unknown stock")?;
        let document = Document::read(&project.xml, self.library.tolerance)?;
        let nesting = document.nesting_units(self.library.tolerance)?;
        let mut placements = vec![];
        for p in layout.placements.iter().filter(|p| p.sheet_id == sheet_id) {
            let unit = project
                .unit_ids
                .iter()
                .position(|id| id == &p.part_id)
                .context("unknown LightBurn unit")?;
            placements.push(UnitPlacement {
                unit,
                transform: p.transform,
            });
        }
        nesting.write_outlined_sheet(
            &placements,
            stock.width,
            stock.height,
            outline.then_some(&stock.outline),
        )
    }
}
