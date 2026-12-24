//! Shared LightBurn import and preserving export for native and WASM surfaces.
use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result, ensure};
use nestbolt_validator::{
    Polygon,
    job::{Job, Layout},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{ImportOptions, Library, LibraryPart, PaperOptions, Request, cutting::Checked};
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
    /// The sheet of the layout that it is for; none for the job sheet and the table
    /// of parts.
    pub sheet_id: Option<String>,
}

pub(super) fn is_project(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".lbrn2") || name.ends_with(".lbrn")
}

impl Library {
    /// Prepare every export before any surface writes files. An explicit format
    /// selects one; otherwise use the source format's preserving default.
    pub fn export_files(
        &self,
        request: &Request,
        layout: &Layout,
        format: Option<&str>,
        sheet_outline: Option<bool>,
    ) -> Result<Vec<ExportFile>> {
        let prepared = request.prepare(self)?;
        let report = prepared.report(layout)?;
        self.cut_files(request, layout, (&prepared, &report), format, sheet_outline)
    }

    /// [`Library::export_files`], and the papers that go beside them: `job-sheet.html`
    /// and `parts.csv`.
    pub fn export_with_papers(
        &self,
        request: &Request,
        layout: &Layout,
        format: Option<&str>,
        sheet_outline: Option<bool>,
        papers: PaperOptions,
    ) -> Result<(Vec<ExportFile>, [ExportFile; 2])> {
        let prepared = request.prepare(self)?;
        let report = prepared.report(layout)?;
        let checked = (&prepared, &report);
        let cuts = self.cut_files(request, layout, checked, format, sheet_outline)?;
        let papers = self.papers(request, layout, checked, &cuts, papers)?;
        Ok((cuts, papers))
    }

    fn cut_files(
        &self,
        request: &Request,
        layout: &Layout,
        (prepared, report): Checked,
        format: Option<&str>,
        sheet_outline: Option<bool>,
    ) -> Result<Vec<ExportFile>> {
        (report.cuttable()).context("the layout does not satisfy the request")?;
        let job = &*report.checked_job(&prepared.job);
        let outlines = &prepared.outlines;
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
        let labels = self.labels(request)?;
        let mut files = vec![];
        // A second file for a sheet that is already cut would invite cutting it twice.
        let cut = |id: &String| request.cut_sheets.contains(id);
        for sheet in layout.sheets.iter().filter(|s| !cut(&s.id)) {
            let mut review = report.review(layout, &sheet.id)?;
            (review.before_cuts).extend(labels.iter().map(|l| l.on_sheet(layout, &sheet.id)));
            for format in &formats {
                let options = crate::export::Options {
                    sheet_outline: sheet_outline.unwrap_or(*format == "lbrn2"),
                };
                let cut_name = |extension| {
                    if sidecars {
                        self.lightburn_filename(layout, &sheet.id).map(|name| {
                            format!("{}-cuts.{extension}", name.trim_end_matches(".lbrn2"))
                        })
                    } else {
                        Ok(format!("{}.{extension}", sheet.id))
                    }
                };
                let (name, text) = match *format {
                    "lbrn2" => (
                        self.lightburn_filename(layout, &sheet.id)?,
                        self.write_lightburn(job, layout, &sheet.id, options.sheet_outline)?,
                    ),
                    "svg" => (
                        cut_name("svg")?,
                        crate::export::svg_with_review_paths(
                            job, layout, &sheet.id, outlines, options, &review,
                        )?,
                    ),
                    "dxf" => (
                        cut_name("dxf")?,
                        crate::export::dxf_with_review_paths(
                            job, layout, &sheet.id, outlines, options, &review,
                        )?,
                    ),
                    _ => unreachable!(),
                };
                ensure!(
                    !name.contains(['/', '\\']) && name != "." && name != "..",
                    "sheet id cannot contain a path separator"
                );
                files.push(ExportFile {
                    name,
                    text,
                    sheet_id: Some(sheet.id.clone()),
                });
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
                && options.mirrored_copies.is_none()
                && options.scale.is_none()
                && options.solid_parts.is_none(),
            "LightBurn imports preserve project layers and geometry; clear the SVG/DXF layer, colour, gap, scale, sheet, engraving layer, solid part and mirrored copy overrides"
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
                id: format!("{stem}-unit-{}", unit.id + 1),
                source: format!("{name}#unit-{}", unit.id + 1),
                name: None,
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
            listed: vec![],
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

    /// Canonical filename, independent of stock ids or user-supplied paths.
    pub fn lightburn_filename(&self, layout: &Layout, sheet_id: &str) -> Result<String> {
        let project = self
            .lightburn
            .as_ref()
            .context("this library has no LightBurn project")?;
        let number = layout
            .sheets
            .iter()
            .position(|s| s.id == sheet_id)
            .context("unknown sheet")?
            + 1;
        let stem = std::path::Path::new(&project.file)
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("project");
        let stem: String = stem
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        Ok(format!("{stem}-sheet-{number}.lbrn2"))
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
        let prepared = request.prepare(self)?;
        let report = prepared.report(layout)?;
        report.cuttable()?;
        let job = &*report.checked_job(&prepared.job);
        let outlines = &prepared.outlines;
        let options = crate::export::Options {
            sheet_outline: sheet_outline.unwrap_or(format == "lbrn2"),
        };
        let mut review = report.review(layout, sheet_id)?;
        let labels = self.labels(request)?;
        (review.before_cuts).extend(labels.iter().map(|l| l.on_sheet(layout, sheet_id)));
        match (&self.lightburn, format) {
            (Some(_), "lbrn2") => {
                self.write_lightburn(job, layout, sheet_id, options.sheet_outline)
            }
            (Some(_), "svg") if request.lead_in.is_some() => crate::export::svg_with_review_paths(
                job, layout, sheet_id, outlines, options, &review,
            ),
            (Some(_), "dxf") if request.lead_in.is_some() => crate::export::dxf_with_review_paths(
                job, layout, sheet_id, outlines, options, &review,
            ),
            (Some(_), _) => anyhow::bail!(
                "export this LightBurn project as lbrn2 to retain its text, images and layer settings"
            ),
            (None, "svg") => crate::export::svg_with_review_paths(
                job, layout, sheet_id, outlines, options, &review,
            ),
            (None, "dxf") => crate::export::dxf_with_review_paths(
                job, layout, sheet_id, outlines, options, &review,
            ),
            (None, "lbrn2") => anyhow::bail!("lbrn2 export requires an imported LightBurn project"),
            _ => anyhow::bail!("format must be svg, dxf or lbrn2"),
        }
    }

    fn write_lightburn(
        &self,
        job: &Job,
        layout: &Layout,
        sheet_id: &str,
        outline: bool,
    ) -> Result<String> {
        let report = nestbolt_validator::job::validate(job, layout)?;
        ensure!(
            report.valid,
            "layout failed independent validation: {:?}",
            report.violations
        );
        let project = self
            .lightburn
            .as_ref()
            .context("missing LightBurn source")?;
        let sheet = layout
            .sheets
            .iter()
            .find(|s| s.id == sheet_id)
            .context("unknown sheet")?;
        let stock = job
            .stocks
            .iter()
            .find(|s| s.id == sheet.stock_id)
            .context("unknown stock")?;
        let document = Document::read(&project.xml, self.tolerance)?;
        let nesting = document.nesting_units(self.tolerance)?;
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
