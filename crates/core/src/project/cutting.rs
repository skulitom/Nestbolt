//! One preparation/report path for CLI, MCP, browser and standalone exports.
use super::*;
use nestbolt_validator::job::{Layout, Report};
use std::collections::HashSet;

/// What a search reports while it runs: its figures, and the layout on request.
pub(super) type ProgressCallback<'a> =
    dyn FnMut(&crate::sheets::Progress, &dyn Fn() -> Option<Layout>) + 'a;

pub struct PreparedRequest {
    pub job: Job,
    pub outlines: HashMap<String, Outline>,
    sources: crate::lead_in::source::Sources,
    cutting_sidecars: bool,
    leads: Option<crate::lead_in::Prepared>,
    lead_options: Option<crate::lead_in::Options>,
    common_options: Option<crate::common_line::Options>,
    quick_start: bool,
    pub(super) placement_anchor: PlacementAnchor,
    keep: Option<Layout>,
    /// Stocks to fill before the others; empty when that is all of them.
    pub(super) first: HashSet<String>,
    /// The part clearance of a sheet with defects, which a kept sheet is.
    pub(super) defect_clearance: f64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CuttingReport {
    #[serde(flatten)]
    pub validation: Report,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub common_line: Option<Vec<crate::common_line::Report>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lead_in: Option<crate::lead_in::LayoutPlan>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placement_anchor: Option<Vec<AnchorMove>>,
    #[serde(skip)]
    sources: Option<crate::lead_in::source::Sources>,
}

impl Request {
    pub fn prepare(&self, library: &Library) -> Result<PreparedRequest> {
        let (job, outlines, defect_clearance) = self.job_and_defect_clearance(library)?;
        let cutting_sidecars = self.lead_in.is_some() && library.lightburn.is_some();
        let sources = if cutting_sidecars {
            library
                .lightburn_cut_sources()?
                .context("missing original cutting sources")?
        } else {
            // Preserving project exports do not use proxy outlines as cuts.
            if library.lightburn.is_some() {
                HashMap::new()
            } else {
                crate::lead_in::source::from_outlines(&job, &outlines)?
            }
        };
        let leads = self
            .lead_in
            .map(|options| {
                crate::lead_in::prepare_sources(&job, &sources, options, &HashMap::new())
            })
            .transpose()?;
        let first: HashSet<String> = std::iter::zip(&self.sheets, &job.stocks)
            .filter(|(sheet, _)| sheet.use_first)
            .map(|(_, stock)| stock.id.clone())
            .collect();
        let first = if first.len() < job.stocks.len() {
            first
        } else {
            HashSet::new()
        };
        Ok(PreparedRequest {
            first,
            job,
            outlines,
            sources,
            cutting_sidecars,
            leads,
            lead_options: self.lead_in,
            common_options: self.common_line,
            quick_start: self.quick_start,
            placement_anchor: self.placement_anchor,
            keep: self.keep.clone().filter(|k| !k.placements.is_empty()),
            defect_clearance,
        })
    }

    /// Recompute from source settings and placed geometry; saved reports are
    /// never used as authority for export or validation.
    pub fn cutting_report(&self, library: &Library, layout: &Layout) -> Result<CuttingReport> {
        self.prepare(library)?.report(layout)
    }
}

impl PreparedRequest {
    pub(super) fn lead_sources(&self) -> Option<&crate::lead_in::source::Sources> {
        self.leads.as_ref().map(|_| &self.sources)
    }

    pub fn report(&self, layout: &Layout) -> Result<CuttingReport> {
        let mut validation = nestbolt_validator::job::validate(&self.job, layout)?;
        if !validation.valid {
            return Ok(CuttingReport {
                validation,
                common_line: None,
                lead_in: None,
                placement_anchor: None,
                sources: None,
            });
        }
        let common_line = self
            .common_options
            .map(|o| crate::common_line::analyze(&self.job, layout, &self.outlines, o))
            .transpose()?;
        let lead_in = self
            .leads
            .as_ref()
            .zip(self.lead_options)
            .map(|(initial, options)| {
                crate::lead_in::finalize_sources(
                    &self.job,
                    &self.sources,
                    layout,
                    options,
                    initial,
                    common_line.as_deref().unwrap_or_default(),
                )
            })
            .transpose()?;
        if let Some(leads) = &lead_in {
            validation.metrics = leads.validation.metrics.clone();
        }
        Ok(CuttingReport {
            validation,
            common_line,
            lead_in,
            placement_anchor: None,
            sources: self.cutting_sidecars.then(|| self.sources.clone()),
        })
    }

    pub fn optimize(
        &self,
        options: crate::sheets::Options,
        progress: impl FnMut(&crate::sheets::Progress, &dyn Fn() -> Option<Layout>),
    ) -> Result<(crate::sheets::SheetResult, CuttingReport)> {
        self.run(options, progress)
            .map_err(|error| explain::failure(&self.job, error))
    }

    fn run(
        &self,
        mut options: crate::sheets::Options,
        mut progress: impl FnMut(&crate::sheets::Progress, &dyn Fn() -> Option<Layout>),
    ) -> Result<(crate::sheets::SheetResult, CuttingReport)> {
        options.quick_start |= self.quick_start;
        if let Some(keep) = &self.keep {
            // Its several short searches start from the layout already on screen.
            options.first_look = false;
            return keep::optimize(self, keep, options, &mut progress);
        }
        if !self.first.is_empty() {
            options.first_look = false;
            let nothing = Layout {
                version: 1,
                units: self.job.units,
                sheets: vec![],
                placements: vec![],
            };
            return keep::optimize(self, &nothing, options, &mut progress);
        }
        let mut preview;
        let progress: &mut ProgressCallback<'_> = if self.placement_anchor.is_none() {
            &mut progress
        } else {
            preview = |p: &crate::sheets::Progress, layout: &dyn Fn() -> Option<Layout>| {
                let search_job = self.leads.as_ref().map_or(&self.job, |p| &p.collision_job);
                progress(p, &|| {
                    anchor::preview(
                        search_job,
                        layout()?,
                        self.placement_anchor,
                        self.leads.is_some(),
                    )
                    .ok()
                })
            };
            &mut preview
        };
        let mut result = self.search(&self.job, self.collision_job(), true, options, progress)?;
        if !self.placement_anchor.is_none() {
            return anchor::finish(
                &self.job,
                result,
                self.placement_anchor,
                self.lead_sources(),
                |l| self.report(l),
            );
        }
        let report = self.report(&result.layout)?;
        ensure!(
            report.validation.valid,
            "final layout failed independent validation"
        );
        if let Some(sheets) = &report.common_line {
            result.riders = sheets.iter().map(|s| s.parts_in_holes).sum();
        }
        result.validation.metrics = report.validation.metrics.clone();
        Ok((result, report))
    }
}

impl PreparedRequest {
    /// The job with reserved lead space around its parts, when leads are requested.
    pub(super) fn collision_job(&self) -> Option<&Job> {
        self.leads.as_ref().map(|p| &p.collision_job)
    }

    /// One search of `job`, which is this request's job or a part of it, with
    /// this request's cutting options. `collision` is the same job with
    /// reserved lead space. The common-line bonus is used when `bonus` is set.
    pub(super) fn search(
        &self,
        job: &Job,
        collision: Option<&Job>,
        bonus: bool,
        options: crate::sheets::Options,
        progress: &mut ProgressCallback<'_>,
    ) -> Result<crate::sheets::SheetResult> {
        let allow_part_in_hole = self.common_options.is_none_or(|o| o.allow_part_in_hole);
        if let Some(common) = self.common_options.filter(|o| bonus && o.search_bonus) {
            crate::sheets::optimize_with_common_bonus(
                collision.unwrap_or(job),
                &crate::common_line::search::Bonus {
                    job,
                    outlines: &self.outlines,
                    options: common,
                },
                options,
                progress,
            )
        } else {
            match collision {
                Some(collision) => crate::sheets::optimize_with_material(
                    collision,
                    job,
                    options,
                    allow_part_in_hole,
                    progress,
                ),
                None => crate::sheets::optimize_with_part_in_hole(
                    job,
                    options,
                    allow_part_in_hole,
                    progress,
                ),
            }
        }
    }
}

impl CuttingReport {
    pub fn review(&self, layout: &Layout, sheet_id: &str) -> Result<crate::export::ReviewPaths> {
        ensure!(
            self.validation.valid,
            "layout failed independent validation: {:?}",
            self.validation.violations
        );
        let mut review = self
            .lead_in
            .as_ref()
            .map(|p| p.review(layout, sheet_id))
            .transpose()?
            .unwrap_or_default();
        let common = self
            .common_line
            .as_ref()
            .and_then(|reports| reports.iter().find(|r| r.sheet_id == sheet_id));
        if let Some(report) = common {
            review.common = report.paths.clone();
            if let Some(cuts) = &report.cuts {
                review.original_cuts = cuts.clone();
            }
        }
        review.outlines_on_cut = self.common_line.is_some() || self.lead_in.is_some();
        if let Some(sources) = &self.sources {
            for p in layout.placements.iter().filter(|p| p.sheet_id == sheet_id) {
                let source = sources
                    .get(&p.part_id)
                    .context("placed copy has no original cutting source")?;
                let transform = crate::curves::Affine::placement(&p.transform)
                    .then(crate::curves::Affine::scale(layout.units.to_mm()));
                review.original_cuts.insert(
                    format!("{}#{}", p.part_id, p.copy_index),
                    source
                        .contours()
                        .map(|(c, _, closed)| crate::export::CutPath {
                            curve: c.transformed(&transform),
                            closed,
                        })
                        .collect(),
                );
            }
        }
        Ok(review)
    }
}
