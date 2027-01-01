//! One preparation/report path for CLI, MCP, browser and standalone exports.
use super::*;
use crate::explain;
use nestbolt_validator::job::{Layout, Metrics, Report};
use std::collections::HashSet;

pub(super) use crate::sheets::ProgressCallback;

/// Hold the engine's shared helper threads, used for parts inside holes, to
/// `threads`. Only the first call in a program counts.
#[cfg(not(target_family = "wasm"))]
pub fn limit_threads(threads: usize) {
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build_global();
}

/// Of searches that failed, the one that placed the most parts says how many
/// fit; the first of equals.
#[cfg(not(target_family = "wasm"))]
fn fullest(failures: Vec<anyhow::Error>) -> Option<anyhow::Error> {
    let placed = |error: &anyhow::Error| {
        let incomplete = error.downcast_ref::<crate::sheets::Incomplete>();
        incomplete.map_or(0, |i| i.placed.len())
    };
    (failures.into_iter()).reduce(|a, b| if placed(&b) > placed(&a) { b } else { a })
}

pub struct PreparedRequest {
    pub job: Job,
    pub outlines: HashMap<String, Outline>,
    sources: crate::lead_in::source::Sources,
    cutting_sidecars: bool,
    leads: Option<crate::lead_in::Prepared>,
    lead_options: Option<crate::lead_in::Options>,
    common_options: Option<crate::common_line::Options>,
    offcut_line: Option<crate::offcut_line::Options>,
    skeleton_cuts: Option<crate::skeleton_cuts::Options>,
    /// The width of the cut that leads or common lines name, or 0.
    kerf_mm: f64,
    /// How far a drawn curve can lie outside the polygon of its part.
    tolerance_mm: f64,
    quick_start: bool,
    pub(super) placement_anchor: PlacementAnchor,
    keep: Option<Layout>,
    /// Kept sheets that are already cut: nothing goes on them.
    pub(super) cut: HashSet<String>,
    /// Stocks to fill before the others; empty when that is all of them.
    pub(super) first: HashSet<String>,
    /// The part clearance of a sheet with defects, which a kept sheet is.
    pub(super) defect_clearance: f64,
}

/// When to say, for searches side by side, that the leads are being checked:
/// once, when no search goes on any more and a layout's leads are in the check.
#[cfg(not(target_family = "wasm"))]
struct LeadsTurn {
    searching: HashSet<u64>,
    checking: HashSet<u64>,
    said: bool,
}

#[cfg(not(target_family = "wasm"))]
impl LeadsTurn {
    fn new(searches: u64) -> Self {
        Self {
            searching: (0..searches).collect(),
            checking: HashSet::new(),
            said: false,
        }
    }

    /// Search `i` begins to check its leads, or it has ended, perhaps in an
    /// error. True when it is time to say it.
    fn comes(&mut self, i: u64, checks: bool) -> bool {
        self.searching.remove(&i);
        if checks {
            self.checking.insert(i);
        } else {
            self.checking.remove(&i);
        }
        let now = !self.said && self.searching.is_empty() && !self.checking.is_empty();
        self.said |= now;
        now
    }
}

/// What to say when the check of the leads took a run past its time limit, which
/// is the search's: nothing when it was short or the limit held. `checking` has
/// the seconds since the progress stage "leads", `all` those of the whole run.
pub fn lead_time_note(checking: Option<f64>, all: f64, limit: f64) -> String {
    let Some(check) = checking.filter(|s| *s >= 1.0 && all >= limit + 1.0) else {
        return String::new();
    };
    format!(" The leads took another {check:.0} s to check, beyond the {limit} s for the search.")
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
    pub offcut_lines: Option<Vec<crate::offcut_line::Line>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skeleton_cuts: Option<crate::skeleton_cuts::Plan>,
    /// With an offcut line or skeleton cuts: the metrics that count what is really left of the
    /// sheets. Layouts are compared by those in `validation`, which know of neither.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metrics_as_cut: Option<Metrics>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placement_anchor: Option<Vec<AnchorMove>>,
    #[serde(skip)]
    sources: Option<crate::lead_in::source::Sources>,
    /// The layout that was checked: this report answers for no other.
    #[serde(skip)]
    pub(super) layout: Layout,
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
        let keep = self.keep.clone().filter(|k| !k.placements.is_empty());
        ensure!(
            keep.is_some() || self.cut_sheets.is_empty(),
            "cut_sheets needs keep, the layout those sheets are in"
        );
        Ok(PreparedRequest {
            first,
            job,
            outlines,
            sources,
            cutting_sidecars,
            leads,
            lead_options: self.lead_in,
            common_options: self.common_line,
            offcut_line: self.offcut_line,
            skeleton_cuts: self.skeleton_cuts,
            kerf_mm: self.kerf_mm(),
            tolerance_mm: library.tolerance,
            quick_start: self.quick_start,
            placement_anchor: self.placement_anchor,
            keep,
            cut: self.cut_sheets.iter().cloned().collect(),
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
                offcut_lines: None,
                skeleton_cuts: None,
                metrics_as_cut: None,
                placement_anchor: None,
                sources: None,
                layout: layout.clone(),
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
        let mut report = CuttingReport {
            validation,
            common_line,
            lead_in,
            offcut_lines: None,
            skeleton_cuts: None,
            metrics_as_cut: None,
            placement_anchor: None,
            sources: self.cutting_sidecars.then(|| self.sources.clone()),
            layout: layout.clone(),
        };
        // The width of the cut, where a setting names it: the offcut line keeps that away too.
        let kerf = self
            .skeleton_cuts
            .map(|o| o.kerf(self.kerf_mm))
            .transpose()?;
        let kerf = kerf.unwrap_or(self.kerf_mm);
        report.offcut_lines = self
            .offcut_line
            .map(|options| {
                let leads = report.lead_footprints(layout)?;
                crate::offcut_line::plan_checked(&self.job, layout, options, kerf, &leads)
            })
            .transpose()?;
        let proxies = HashMap::new();
        report.skeleton_cuts = self
            .skeleton_cuts
            .map(|options| {
                let known = crate::skeleton_cuts::Known {
                    kerf_mm: self.kerf_mm,
                    tolerance_mm: self.tolerance_mm,
                    // A LightBurn part's outline is not what its cutting files have.
                    outlines: if self.cutting_sidecars {
                        &proxies
                    } else {
                        &self.outlines
                    },
                    offcut_lines: report.offcut_lines.as_deref().unwrap_or_default(),
                };
                crate::skeleton_cuts::plan_checked(&self.job, layout, options, &known)
            })
            .transpose()?;
        report.metrics_as_cut = report.count_what_is_left(&self.job, layout);
        Ok(report)
    }

    pub fn optimize(
        &self,
        options: crate::sheets::Options,
        progress: impl FnMut(&crate::sheets::Progress, &dyn Fn() -> Option<Layout>),
    ) -> Result<(crate::sheets::SheetResult, CuttingReport)> {
        self.run(options, progress)
            .map_err(|error| explain::failure(&self.job, self.collision_job(), error))
    }

    /// Several independent searches side by side, one thread and one seed each
    /// (`options.seed` and the ones after it), keeping the best result. It
    /// equals `optimize` with the seed it reports. `repeatable` then says that
    /// every search finished its work, so that the choice repeats too.
    #[cfg(not(target_family = "wasm"))]
    pub fn optimize_best(
        &self,
        options: crate::sheets::Options,
        searches: usize,
        mut progress: impl FnMut(&crate::sheets::Progress),
    ) -> Result<(crate::sheets::SheetResult, CuttingReport)> {
        if searches <= 1 {
            return self.optimize(options, |p, _| progress(p));
        }
        let results: Vec<_> = std::thread::scope(|scope| {
            let (tx, rx) = std::sync::mpsc::channel();
            let running: Vec<_> = (0..searches as u64)
                .map(|i| {
                    let (tx, mut options) = (tx.clone(), options);
                    options.seed = options.seed.wrapping_add(i);
                    scope.spawn(move || {
                        let found = self.run(options, |p, _| {
                            let _ = tx.send((i, Some(*p)));
                        });
                        let _ = tx.send((i, None));
                        found
                    })
                })
                .collect();
            drop(tx);
            // Report as one search does. In a fill, more material can be better
            // or worse, so there the first search speaks for all.
            let mut best: Option<(usize, f64)> = None;
            let mut turn = LeadsTurn::new(searches as u64);
            // What was told last, and the furthest clock of them all.
            let mut told = crate::sheets::Progress {
                elapsed_seconds: 0.0,
                stage: crate::sheets::LEADS_STAGE,
                sheets: 0,
                material: 0.0,
            };
            let mut seconds = 0.0_f64;
            for (i, p) in rx {
                if let Some(p) = p.filter(|p| p.elapsed_seconds.is_finite()) {
                    seconds = seconds.max(p.elapsed_seconds);
                }
                let Some(p) = p.filter(|p| p.stage != crate::sheets::LEADS_STAGE) else {
                    if turn.comes(i, p.is_some()) {
                        told.elapsed_seconds = seconds;
                        told.stage = crate::sheets::LEADS_STAGE;
                        progress(&told);
                    }
                    continue;
                };
                let now = (p.sheets, p.material);
                if self.job.mode != Mode::All {
                    if i == 0 {
                        told = p;
                        progress(&told);
                    }
                } else if best.is_none_or(|b| now < b) {
                    best = Some(now);
                    told = p;
                    progress(&told);
                }
            }
            running
                .into_iter()
                .map(|r| r.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
                .collect()
        });
        let repeatable = results
            .iter()
            .all(|r| r.as_ref().is_ok_and(|(found, _)| found.repeatable));
        let mut best = None;
        let mut failures = vec![];
        for result in results {
            match result {
                Ok(found) => {
                    let metrics =
                        |r: &(crate::sheets::SheetResult, _)| r.0.validation.metrics.clone();
                    let replaces =
                        best.as_ref()
                            .is_none_or(|b| match (metrics(&found), metrics(b)) {
                                (Some(new), Some(old)) => {
                                    crate::optimize::better(&new, &old, self.job.mode)
                                }
                                (new, old) => new.is_some() && old.is_none(),
                            });
                    if replaces {
                        best = Some(found);
                    }
                }
                Err(error) => failures.push(error),
            }
        }
        let (mut result, report) = best.ok_or_else(|| {
            explain::failure(
                &self.job,
                self.collision_job(),
                fullest(failures).expect("a search ended"),
            )
        })?;
        result.repeatable = repeatable;
        Ok((result, report))
    }

    /// How many searches to run side by side unless told: half the logical
    /// processors, at most four, and fewer for jobs whose collision data is
    /// large, as in the browser.
    #[cfg(not(target_family = "wasm"))]
    pub fn default_searches(&self) -> usize {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get() / 2);
        let copies: u64 = self.job.parts.iter().map(|p| u64::from(p.quantity)).sum();
        let vertices: u64 = self
            .job
            .parts
            .iter()
            .map(|p| {
                let points = p
                    .geometry
                    .iter()
                    .map(|g| g.outer.len() + g.holes.iter().map(Vec::len).sum::<usize>());
                points.sum::<usize>() as u64 * u64::from(p.quantity)
            })
            .sum();
        let most = match (vertices, copies) {
            (500_000.., _) => 1,
            (_, 1001..) => 2,
            _ => 4,
        };
        cores.clamp(1, most)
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
        let seconds = options.timing.pick(result.elapsed_seconds, result.work);
        self.say_leads(seconds, &result.history, progress);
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
    /// Say that the search is over and the leads are checked now. A large order
    /// takes a while, and no layout comes in that time. `seconds` are those of
    /// the clock that `history`, the search's own progress, was told by. Past a
    /// real-time limit that clock has no number, so those of before count.
    pub(super) fn say_leads(
        &self,
        seconds: f64,
        history: &[crate::sheets::Progress],
        progress: &mut ProgressCallback<'_>,
    ) {
        if self.leads.is_some() {
            let last = history.last();
            let told = history.iter().map(|p| p.elapsed_seconds);
            let now = crate::sheets::Progress {
                elapsed_seconds: told.filter(|s| s.is_finite()).fold(seconds, f64::max),
                stage: crate::sheets::LEADS_STAGE,
                sheets: last.map_or(0, |p| p.sheets),
                material: last.map_or(0.0, |p| p.material),
            };
            progress(&now, &|| None);
        }
    }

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
    /// The check, with the metrics that count what is really left: for a finished result only.
    pub fn as_cut(&self) -> Report {
        let mut report = self.validation.clone();
        if let Some(metrics) = &self.metrics_as_cut {
            report.metrics = Some(metrics.clone());
        }
        report
    }

    /// What the offcut line cuts off a sheet, if it does.
    pub(crate) fn behind_line(&self, sheet_id: &str) -> Option<&crate::offcut_line::Line> {
        let mut lines = self.offcut_lines.iter().flatten();
        lines.find(|l| l.sheet_id == sheet_id && !l.pieces.is_empty())
    }

    /// Whether skeleton cuts leave nothing of a sheet, since no offcut line keeps a piece.
    pub(crate) fn nothing_left(&self, sheet_id: &str) -> bool {
        let plan = self.skeleton_cuts.as_ref();
        plan.is_some_and(|p| p.breaks_up(sheet_id)) && self.behind_line(sheet_id).is_none()
    }

    /// The validator counts the strip above the last sheet's parts as saved. With an offcut
    /// line that is what the line cuts off, and with skeleton cuts alone it is nothing.
    fn count_what_is_left(&self, job: &Job, layout: &Layout) -> Option<Metrics> {
        if self.offcut_lines.is_none() && self.skeleton_cuts.is_none() {
            return None;
        }
        let mut metrics = self.validation.metrics.clone()?;
        let Some(last) = metrics.last_sheet_id.as_deref() else {
            return Some(metrics);
        };
        let (area, height) = match self.behind_line(last) {
            Some(line) => {
                let heights = line.pieces.iter().map(|p| p.height_mm);
                let area = line.pieces.iter().map(|p| p.area_mm2).sum();
                (area, heights.fold(0.0, f64::max))
            }
            None if self.nothing_left(last) => (0.0, 0.0),
            None => return Some(metrics),
        };
        let sheet = layout.sheets.iter().find(|s| s.id == last)?;
        let stock = job.stocks.iter().find(|s| s.id == sheet.stock_id)?;
        metrics.last_sheet_used_height = (stock.height - height / job.units.to_mm()).max(0.0);
        let before = metrics.material_area;
        metrics.trailing_offcut_area = area;
        metrics.material_area = (metrics.full_stock_area - area).max(0.0);
        if before > 0.0 && metrics.material_area > 0.0 {
            metrics.normalized_material *= metrics.material_area / before;
            metrics.utilization = metrics.placed_area / metrics.material_area;
        }
        Some(metrics)
    }

    /// The space that placed leads take, by sheet, in the layout's own coordinates.
    pub(crate) fn lead_footprints<'a>(
        &self,
        layout: &'a Layout,
    ) -> Result<std::collections::BTreeMap<&'a str, Vec<nestbolt_validator::Footprint>>> {
        let mut footprints = std::collections::BTreeMap::new();
        let Some(leads) = &self.lead_in else {
            return Ok(footprints);
        };
        let placements: HashMap<_, _> = (layout.placements.iter())
            .map(|p| ((p.part_id.as_str(), p.copy_index), p))
            .collect();
        for allowance in leads.allowances() {
            let placed = placements[&(allowance.part_id.as_str(), allowance.copy_index)];
            let paths = (allowance.paths.iter())
                .map(|path| path.transformed(placed.transform, layout.units))
                .collect::<Result<Vec<_>>>()?;
            footprints
                .entry(placed.sheet_id.as_str())
                .or_insert_with(Vec::new)
                .push(nestbolt_validator::leads::footprint(
                    &paths,
                    allowance.kerf_mm,
                )?);
        }
        Ok(footprints)
    }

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
        let line = (self.offcut_lines.iter().flatten()).find(|l| l.sheet_id == sheet_id);
        review.offcut = line.map(|l| l.contours().collect()).unwrap_or_default();
        let cuts = self.skeleton_cuts.as_ref().and_then(|p| p.sheet(sheet_id));
        review.skeleton = cuts.map(|c| c.contours().collect()).unwrap_or_default();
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

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;
    use crate::sheets::Incomplete;

    #[test]
    fn the_failed_search_that_placed_the_most_is_quoted() {
        let held = |seconds, n| -> anyhow::Error {
            let placed = vec!["p".to_string(); n];
            Incomplete { seconds, placed }.into()
        };
        let pick = |failures| {
            let error = fullest(failures).unwrap();
            error.downcast_ref::<Incomplete>().unwrap().seconds
        };
        // The seconds only tell them apart. Equal ones give the first.
        assert_eq!(pick(vec![held(1.0, 3), held(2.0, 5), held(3.0, 5)]), 2.0);
        assert_eq!(pick(vec![anyhow::anyhow!("no time"), held(4.0, 1)]), 4.0);
        let same = fullest(vec![anyhow::anyhow!("one"), anyhow::anyhow!("two")]);
        assert_eq!(same.unwrap().to_string(), "one");
        assert!(fullest(vec![]).is_none());
    }

    #[test]
    fn the_lead_check_is_told_with_a_time_also_past_the_real_time_limit() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="30mm" viewBox="0 0 40 30"><path d="M0 0H40V30H0Z"/></svg>"#;
        let library =
            Library::import(&[("a.svg".into(), svg.into())], &Default::default()).unwrap();
        let request = serde_json::json!({"parts": [{"id": library.parts[0].id}],
            "sheets": [{"width_mm": 100, "height_mm": 100}], "lead_in": {"kerf_mm": 0.2}});
        let request: Request = serde_json::from_value(request).unwrap();
        let prepared = request.prepare(&library).unwrap();
        let at = |elapsed_seconds| crate::sheets::Progress {
            elapsed_seconds,
            stage: "warm",
            sheets: 2,
            material: 1.5,
        };
        // Past the limit the work clock stands at infinity.
        for (history, seconds) in [
            (vec![at(1.0), at(f64::INFINITY)], 2.0),
            (vec![at(3.0), at(f64::INFINITY)], 3.0),
            (vec![], 2.0),
        ] {
            let mut told = vec![];
            prepared.say_leads(2.0, &history, &mut |p, _| told.push(*p));
            assert_eq!(told.len(), 1);
            assert_eq!((told[0].stage, told[0].elapsed_seconds), ("leads", seconds));
            let sheets = if history.is_empty() { 0 } else { 2 };
            assert_eq!(told[0].sheets, sheets);
        }
    }

    #[test]
    fn the_lead_check_is_told_when_the_last_search_is_over_and_leads_are_still_checked() {
        // Each step: the search, whether it begins its check, and whether to say so.
        for steps in [
            vec![(0, true, true), (0, false, false)],
            vec![
                (1, true, false),
                (0, true, true),
                (1, false, false),
                (0, false, false),
            ],
            // The last search fails while another one's leads are in the check,
            vec![(0, true, false), (1, false, true), (0, false, false)],
            // or after that check, or every search fails.
            vec![(0, true, false), (0, false, false), (1, false, false)],
            vec![(0, false, false), (1, false, false)],
        ] {
            let searches = steps.iter().map(|s| s.0).max().unwrap() + 1;
            let mut turn = LeadsTurn::new(searches);
            for (i, checks, say) in &steps {
                assert_eq!(turn.comes(*i, *checks), *say, "{steps:?} at {i}");
            }
        }
    }
}
