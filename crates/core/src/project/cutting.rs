//! One preparation/report path for CLI, MCP, browser and standalone exports.
use std::borrow::Cow;
use std::collections::HashSet;

use super::missing::{Ended, Limits, not_placed};
use super::*;
use crate::construct::Unfit;
use crate::control::{Interrupted, Stop, StopReason};
use crate::sheets::{Incomplete, NoLayout, Options, SheetResult, without_quota};
use nestbolt_validator::job::{Layout, Report, validate};

/// What a search reports while it runs: its figures, and the layout on request.
pub(super) type ProgressCallback<'a> =
    dyn FnMut(&crate::sheets::Progress, &dyn Fn() -> Option<Layout>) + 'a;

/// Hold the engine's shared helper threads, used for parts inside holes, to
/// `threads`, or to the computer's own number for 0. Only the first call in a
/// program counts. They wait for the next search when one ends; their name tells
/// them from its own threads, which do not.
#[cfg(not(target_family = "wasm"))]
pub fn limit_threads(threads: usize) {
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|i| format!("helper-{}", i + 1))
        .build_global();
}

/// `job` without some of its parts.
fn without<'j>(job: &'j Job, left_out: &HashSet<String>) -> Cow<'j, Job> {
    if left_out.is_empty() {
        return Cow::Borrowed(job);
    }
    let mut job = job.clone();
    job.parts.retain(|p| !left_out.contains(&p.id));
    Cow::Owned(job)
}

pub struct PreparedRequest {
    pub job: Job,
    pub outlines: HashMap<String, Outline>,
    sources: crate::lead_in::source::Sources,
    cutting_sidecars: bool,
    leads: Option<crate::lead_in::Prepared>,
    pub(super) lead_options: Option<crate::lead_in::Options>,
    common_options: Option<crate::common_line::Options>,
    quick_start: bool,
    pub(super) placement_anchor: PlacementAnchor,
    /// A layout without some of the parts is a result, and can be cut.
    allow_missing: bool,
    pub(super) keep: Option<Layout>,
    /// Kept sheets that are already cut: nothing goes on them.
    pub(super) cut: HashSet<String>,
    /// Stocks to fill before the others; empty when that is all of them.
    pub(super) first: HashSet<String>,
    /// Stocks that are rolls, each with the length that there is of it. In `job` it has what the parts
    /// can need of that.
    pub(super) rolls: HashMap<String, f64>,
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
    /// The pieces to cut off the rolls of the request.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cut_off: Vec<CutOff>,
    /// What an incomplete layout has no place for, when nothing else is wrong with
    /// it. `valid` is false then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<Missing>,
    /// The parts that a fill mode left out, when the request has several. Leaving
    /// parts out is what these modes are for, so the layout is valid without them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<MissingPart>,
    #[serde(skip)]
    sources: Option<crate::lead_in::source::Sources>,
    /// The check of what an incomplete layout holds, when the request allows
    /// missing parts: it keeps every other rule.
    #[serde(skip)]
    pub(super) held: Option<Report>,
}

/// A request, and a layout as it was checked against it: once for all that is written
/// of it, since planning its lead-ins can take many seconds.
pub(super) type Checked<'a> = (&'a PreparedRequest, &'a CuttingReport);

impl Request {
    pub fn prepare(&self, library: &Library) -> Result<PreparedRequest> {
        let (mut job, outlines, defect_clearance) = self.job_and_defect_clearance(library)?;
        let rolls = self.shorten_rolls(&mut job)?;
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
            rolls,
            job,
            outlines,
            sources,
            cutting_sidecars,
            leads,
            lead_options: self.lead_in,
            common_options: self.common_line,
            quick_start: self.quick_start,
            placement_anchor: self.placement_anchor,
            allow_missing: self.allow_missing,
            keep,
            cut: self.cut_sheets.iter().cloned().collect(),
            defect_clearance,
        })
    }

    /// Recompute from source settings and placed geometry; saved reports are
    /// never used as authority for export or validation.
    pub fn cutting_report(&self, library: &Library, layout: &Layout) -> Result<CuttingReport> {
        self.prepare_for(library, layout)?.report(layout)
    }
}

impl PreparedRequest {
    pub(super) fn lead_sources(&self) -> Option<&crate::lead_in::source::Sources> {
        self.leads.as_ref().map(|_| &self.sources)
    }

    /// Check a layout of this request. One that only lacks parts is not valid, and
    /// its report says which; it can be cut when the request allows that.
    pub fn report(&self, layout: &Layout) -> Result<CuttingReport> {
        let mut report = self.checked(layout)?;
        report.cut_off = self.cut_off(layout)?;
        Ok(report)
    }

    fn checked(&self, layout: &Layout) -> Result<CuttingReport> {
        let mut report = self.report_on(&self.job, layout)?;
        if self.job.mode != Mode::All {
            if report.validation.valid {
                report.left_out = self.left_out(layout)?;
            }
            return Ok(report);
        }
        if report.validation.valid {
            return Ok(report);
        }
        let rest = without_quota(&self.job);
        let held = if self.allow_missing {
            self.report_on(&rest, layout)?
        } else {
            CuttingReport::of(validate(&rest, layout)?)
        };
        if !held.validation.valid {
            return Ok(report);
        }
        self.incomplete(held, layout, &self.limits()?, Ended::Given)
    }

    /// The parts a fill left out. Of a single part it is only less than the most
    /// that was asked for.
    fn left_out(&self, layout: &Layout) -> Result<Vec<MissingPart>> {
        if self.job.parts.len() < 2 || not_placed(&self.job, layout).is_empty() {
            return Ok(vec![]);
        }
        Ok(self.missing_parts(layout, &self.limits()?))
    }

    /// The report on a layout that lacks parts, from the one on what it holds.
    fn incomplete(
        &self,
        held: CuttingReport,
        layout: &Layout,
        limits: &Limits,
        ended: Ended,
    ) -> Result<CuttingReport> {
        let metrics = held.validation.metrics.clone();
        let metrics = metrics.context("missing material metrics")?;
        Ok(CuttingReport {
            missing: Some(self.missing(layout, metrics, limits, ended)),
            validation: validate(&self.job, layout)?,
            held: self.allow_missing.then_some(held.validation),
            ..held
        })
    }

    /// Check a layout against `job`, which is this request's own or that without
    /// the rule that every part is placed.
    pub(super) fn report_on(&self, job: &Job, layout: &Layout) -> Result<CuttingReport> {
        let mut validation = validate(job, layout)?;
        if !validation.valid {
            return Ok(CuttingReport::of(validation));
        }
        let common_line = self
            .common_options
            .map(|o| crate::common_line::analyze(job, layout, &self.outlines, o))
            .transpose()?;
        let lead_in = self
            .leads
            .as_ref()
            .zip(self.lead_options)
            .map(|(initial, options)| {
                crate::lead_in::finalize_sources(
                    job,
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
            common_line,
            lead_in,
            sources: self.cutting_sidecars.then(|| self.sources.clone()),
            ..CuttingReport::of(validation)
        })
    }

    /// Nest the request. Without a place for every part the best layout is the
    /// result when the request allows that, and comes with a [`NotAllPlaced`] error
    /// when it does not. What is certain to fail is refused before any search.
    pub fn optimize(
        &self,
        options: Options,
        mut progress: impl FnMut(&crate::sheets::Progress, &dyn Fn() -> Option<Layout>),
    ) -> Result<(SheetResult, CuttingReport)> {
        let limits = self.limits()?;
        self.refuse(&limits, options)?;
        let found = self.attempt(&limits, options, &mut progress);
        self.conclude(found, &limits, options)
    }

    /// Several independent searches side by side, one thread and one seed each
    /// (`options.seed` and the ones after it), keeping the best result. It
    /// equals `optimize` with the seed it reports. `repeatable` then says that
    /// every search finished its work, so that the choice repeats too.
    #[cfg(not(target_family = "wasm"))]
    pub fn optimize_best(
        &self,
        options: Options,
        searches: usize,
        mut progress: impl FnMut(&crate::sheets::Progress),
    ) -> Result<(SheetResult, CuttingReport)> {
        if searches <= 1 {
            return self.optimize(options, |p, _| progress(p));
        }
        let limits = self.limits()?;
        self.refuse(&limits, options)?;
        // Started later by one of the searches, they would bear its name.
        limit_threads(0);
        let results: Vec<_> = std::thread::scope(|scope| {
            let (tx, rx) = std::sync::mpsc::channel();
            let running: Vec<_> = (0..searches as u64)
                .map(|i| {
                    let (tx, mut options, limits) = (tx.clone(), options, &limits);
                    options.seed = options.seed.wrapping_add(i);
                    let search = move || {
                        self.attempt(limits, options, &mut |p, _| {
                            let _ = tx.send((i, *p));
                        })
                    };
                    std::thread::Builder::new()
                        .name(format!("search-{}", i + 1))
                        .spawn_scoped(scope, search)
                        .expect("the system starts a thread")
                })
                .collect();
            drop(tx);
            // Report as one search does. In a fill, more material can be better
            // or worse, so there the first search speaks for all.
            let mut best: Option<(usize, f64)> = None;
            for (i, p) in rx {
                let now = (p.sheets, p.material);
                if self.job.mode != Mode::All {
                    if i == 0 {
                        progress(&p);
                    }
                } else if best.is_none_or(|b| now < b) {
                    best = Some(now);
                    progress(&p);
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
        let mut failure = None;
        for result in results {
            match result {
                Ok(found) => {
                    if best.as_ref().is_none_or(|best| self.better(&found, best)) {
                        best = Some(found);
                    }
                }
                Err(error) => failure = failure.or(Some(error)),
            }
        }
        let found = best
            .map(|(result, report)| {
                let result = SheetResult {
                    repeatable,
                    ..result
                };
                (result, report)
            })
            .ok_or_else(|| failure.expect("a search ended"));
        self.conclude(found, &limits, options)
    }

    /// A layout with every part is better than one without some, and of two that
    /// lack parts, the one that covers more.
    #[cfg(not(target_family = "wasm"))]
    fn better(
        &self,
        new: &(SheetResult, CuttingReport),
        old: &(SheetResult, CuttingReport),
    ) -> bool {
        match (&new.1.missing, &old.1.missing) {
            (Some(new), Some(old)) => {
                crate::optimize::better(&new.metrics, &old.metrics, Mode::FillArea)
            }
            (None, Some(_)) => true,
            (Some(_), None) => false,
            (None, None) => match (&new.0.validation.metrics, &old.0.validation.metrics) {
                (Some(new), Some(old)) => crate::optimize::better(new, old, self.job.mode),
                (new, old) => new.is_some() && old.is_none(),
            },
        }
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

    /// Refuse at once a nest that is certain to lack parts. When the request allows
    /// that, only one with nothing left to place.
    fn refuse(&self, limits: &Limits, options: Options) -> Result<()> {
        let certain = !limits.too_large.is_empty() || limits.short.is_some();
        let mut parts = self.job.parts.iter();
        let hopeless = self.keep.is_none()
            && parts.all(|p| p.quantity == 0 || limits.too_large.contains(&p.id));
        if self.job.mode != Mode::All || !certain || self.allow_missing && !hopeless {
            return Ok(());
        }
        options.validate()?;
        Err(self.refusal(limits, options, Ended::AtOnce))
    }

    /// The error of a nest without a layout. What the request keeps has a place.
    fn refusal(&self, limits: &Limits, options: Options, ended: Ended) -> anyhow::Error {
        let empty = Layout {
            version: 1,
            units: self.job.units,
            sheets: vec![],
            placements: vec![],
        };
        let refuse = || {
            let rest = without_quota(&self.job);
            let kept = match &self.keep {
                Some(keep) => validate(&rest, keep)?.valid.then(|| keep.clone()),
                None => None,
            };
            let layout = kept.unwrap_or(empty);
            let held = CuttingReport::of(validate(&rest, &layout)?);
            let report = self.incomplete(held, &layout, limits, ended)?;
            let missing = report.missing.clone().context("nothing is missing")?;
            let metrics = missing.metrics.clone();
            let validation = report.validation.clone();
            Ok(NotAllPlaced {
                result: SheetResult::without_search(options, layout, validation, metrics),
                report,
                missing,
            })
        };
        refuse().map_or_else(|error: anyhow::Error| error, anyhow::Error::from)
    }

    /// Hand over what a nest found. A layout without some of the parts is a result
    /// only for a request that allows it. More time or sheets are not what it lacks
    /// when it was stopped by hand.
    fn conclude(
        &self,
        found: Result<(SheetResult, CuttingReport)>,
        limits: &Limits,
        options: Options,
    ) -> Result<(SheetResult, CuttingReport)> {
        let stopped = options.stop.is_some_and(Stop::is_stopped);
        match found.and_then(|found| self.off_the_rolls(found)) {
            Ok((result, report)) => match &report.missing {
                Some(_) if stopped && !self.allow_missing => {
                    Err(Interrupted(StopReason::Cancelled).into())
                }
                Some(missing) if !self.allow_missing || result.layout.placements.is_empty() => {
                    Err(NotAllPlaced {
                        missing: missing.clone(),
                        result,
                        report,
                    }
                    .into())
                }
                _ => Ok((result, report)),
            },
            Err(error) => {
                // A part that is too large by the test of the search alone.
                if let Some(unfit) = error.downcast_ref::<Unfit>() {
                    let mut limits = limits.clone();
                    limits.too_large.insert(unfit.part.clone());
                    return Err(self.refusal(&limits, options, Ended::AtOnce));
                }
                if error.is::<NoLayout>() {
                    let ended = Ended::Searched(options.seconds);
                    return Err(self.refusal(limits, options, ended));
                }
                Err(error)
            }
        }
    }

    /// One nest of what `limits` leaves to try. A layout without some of the parts
    /// is a result here too, and its report names them.
    fn attempt(
        &self,
        limits: &Limits,
        mut options: Options,
        progress: &mut ProgressCallback<'_>,
    ) -> Result<(SheetResult, CuttingReport)> {
        options.quick_start |= self.quick_start;
        let mut limits = limits.clone();
        if self.job.mode != Mode::All {
            // These modes leave out what is too large themselves.
            limits = Limits::default();
        }
        loop {
            let error = match self.nest(&limits, options, progress) {
                Err(error) => error,
                found => return found,
            };
            match error.downcast_ref::<Unfit>() {
                Some(unfit)
                    if self.allow_missing && limits.too_large.insert(unfit.part.clone()) => {}
                _ => return Err(error),
            }
        }
    }

    fn nest(
        &self,
        limits: &Limits,
        mut options: Options,
        progress: &mut ProgressCallback<'_>,
    ) -> Result<(SheetResult, CuttingReport)> {
        let nothing = Layout {
            version: 1,
            units: self.job.units,
            sheets: vec![],
            placements: vec![],
        };
        let around = match &self.keep {
            Some(keep) => Some(keep),
            None => (!self.first.is_empty()).then_some(&nothing),
        };
        let mut full = None;
        let result = if let Some(keep) = around {
            // Its several short searches start from the layout already on screen.
            options.first_look = false;
            match keep::optimize(self, keep, &limits.too_large, options, progress) {
                Err(error) => {
                    let incomplete = error.downcast::<Incomplete>()?;
                    full = incomplete.full;
                    *incomplete.found
                }
                complete => return complete,
            }
        } else {
            let mut preview;
            let progress: &mut ProgressCallback<'_> = if self.placement_anchor.is_none() {
                progress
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
            let job = without(&self.job, &limits.too_large);
            let collision = self.collision_job().map(|c| without(c, &limits.too_large));
            match self.search(&job, collision.as_deref(), true, options, progress) {
                Err(error) => *error.downcast::<Incomplete>()?.found,
                Ok(result) => result,
            }
        };
        let requested: u32 = self.job.parts.iter().map(|p| p.quantity).sum();
        if self.job.mode != Mode::All || result.layout.placements.len() == requested as usize {
            let (result, mut report) = self.finish(&self.job, result)?;
            if self.job.mode != Mode::All {
                report.left_out = self.left_out(&result.layout)?;
            }
            return Ok((result, report));
        }
        let ended = match full {
            Some(sheets) => Ended::Full(sheets),
            None if options.stop.is_some_and(Stop::is_stopped) => Ended::Stopped,
            None if result.cut_short => Ended::CutShort(options.seconds),
            None => Ended::Searched(options.seconds),
        };
        let rest = without_quota(&self.job);
        let result = SheetResult {
            validation: validate(&rest, &result.layout)?,
            ..result
        };
        let (mut result, held) = self.finish(&rest, result)?;
        let report = self.incomplete(held, &result.layout, limits, ended)?;
        result.validation = report.validation.clone();
        Ok((result, report))
    }

    /// Anchor and check the layout of a search.
    fn finish(&self, job: &Job, mut result: SheetResult) -> Result<(SheetResult, CuttingReport)> {
        if !self.placement_anchor.is_none() {
            return anchor::finish(
                job,
                result,
                self.placement_anchor,
                self.lead_sources(),
                |l| self.report_on(job, l),
            );
        }
        let report = self.report_on(job, &result.layout)?;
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
        options: Options,
        progress: &mut ProgressCallback<'_>,
    ) -> Result<SheetResult> {
        let allow_part_in_hole = self.common_options.is_none_or(|o| o.allow_part_in_hole);
        let few = self.beside_a_roll(job)?.map(|needed| {
            let only = |job: &Job| {
                let mut job = job.clone();
                job.stocks.retain(|s| needed.contains(&s.id));
                job
            };
            (only(job), collision.map(only))
        });
        let (job, collision) = match &few {
            Some((job, collision)) => (job, collision.as_ref()),
            None => (job, collision),
        };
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
    /// A report with nothing but the check.
    fn of(validation: Report) -> Self {
        Self {
            validation,
            common_line: None,
            lead_in: None,
            placement_anchor: None,
            cut_off: vec![],
            missing: None,
            left_out: vec![],
            sources: None,
            held: None,
        }
    }

    /// The check that a layout must pass to be cut, quoted or measured. For a
    /// layout that lacks parts it is the one of what it holds, and only when the
    /// request allows missing parts.
    pub fn cuttable(&self) -> Result<&Report> {
        if self.validation.valid {
            return Ok(&self.validation);
        }
        if let Some(held) = &self.held {
            return Ok(held);
        }
        let refused = |words| Err(Failure::new(FailureCode::LayoutRefused, words).into());
        if let Some(missing) = &self.missing {
            return refused(format!(
                "{}. To use it as it is, set allow_missing to true in the request",
                missing.message
            ));
        }
        refused(format!(
            "layout failed independent validation: {:?}",
            self.validation.violations
        ))
    }

    /// `job` as [`CuttingReport::cuttable`] checked the layout: for one that lacks
    /// parts, without the rule that every part is placed.
    pub(crate) fn checked_job<'j>(&self, job: &'j Job) -> Cow<'j, Job> {
        if self.validation.valid {
            Cow::Borrowed(job)
        } else {
            Cow::Owned(without_quota(job))
        }
    }

    pub fn review(&self, layout: &Layout, sheet_id: &str) -> Result<crate::export::ReviewPaths> {
        self.cuttable()?;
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
