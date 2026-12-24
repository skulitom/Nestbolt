//! Sparrow-style overlap minimisation for fixed rectangular sheets.
//!
//! Every physical sheet is an unmodified jagua strip of fixed width in a frame
//! rotated by -90 degrees, so the strip's variable axis is the sheet's +Y axis.
//! Parts leave the least-filled sheet one at a time: each insertion first looks
//! for a free gap, then lets Sparrow's separator resolve the overlap it causes.
//! The remaining last sheet is shortened by Sparrow's exploration and compression
//! phases. Collision proxies match the constructor (outer contours with holes
//! reserved, one hull around multipart parts). Every accepted layout passes the
//! independent original-geometry checker. This is a wall-clock benchmark search;
//! it makes no repeatability promise.

use anyhow::{Context, Result, ensure};
use jagua_rs::{
    Instant,
    geometry::{DTransformation, geo_enums::RotationRange},
    io::import::Importer,
    probs::spp::{
        entities::{SPInstance, SPPlacement, SPProblem},
        io,
    },
};
use nestbolt_validator::{
    RigidTransform,
    job::{Job, Layout, Metrics, Mode, Placement, Report, Rotations, Sheet, validate},
};
use rand::{Rng, RngExt, SeedableRng, rngs::Xoshiro256PlusPlus};
use serde::Serialize;
use serde_json::json;
use sparrow::config::DEFAULT_SPARROW_CONFIG;

use crate::clock::{Clock, Deadline, Timing, Work};
use crate::construct::{
    Options as ConstructOptions, conversion_guard, engine_separation, proxy_points,
};
use crate::control::{Control, Interrupted, Stop, StopReason};
use crate::optimize::Fit;

mod fill_count;
mod native;
mod vstrip;

#[derive(Clone, Copy, Debug)]
pub struct Options<'a> {
    /// Total wall-clock budget, including the warm start and final checks. A
    /// search on the clock runs past it only for a first layout, as
    /// `first_layout_seconds` allows.
    pub seconds: f64,
    pub seed: u64,
    /// Try a conservative rectangle incumbent before ordinary construction.
    /// Opt-in: skips the ordinary warm start only when independently valid.
    pub quick_start: bool,
    /// Share of the budget given to the deterministic repacking warm start.
    pub warm_fraction: f64,
    /// Share of the separator time reserved for Sparrow's compression phase.
    pub compress_fraction: f64,
    /// Number of trailing sheets laid end to end in one virtual strip.
    pub window: usize,
    /// Wall-clock benchmarks, or repeatable work budgets.
    pub timing: Timing,
    /// Real-time limit of a repeatable work budget, at least `seconds` (default
    /// `seconds`). A slower machine than the reference PC can allow more real
    /// time so the same work still finishes; wall-clock runs ignore it.
    pub time_limit: Option<f64>,
    /// Report one quick layout before the holes are filled, for someone who is
    /// watching. It costs a little of a wall-clock budget; repeatable runs ignore it.
    pub first_look: bool,
    /// How long, in real seconds from its start, a wall-clock search with a shorter
    /// budget may take to build its first layout: a short budget on a busy computer
    /// then ends a little late, not without a layout. 0 holds the search to its
    /// budget; repeatable runs ignore it.
    pub first_layout_seconds: f64,
    /// Ends the search early when raised. The result is then the best complete
    /// layout so far, and never repeatable; with none yet the search fails with
    /// [`StopReason::Cancelled`], and with what it had placed as an [`Incomplete`].
    pub stop: Option<&'a Stop>,
    /// Another search follows if this one finds no room for every part, so it ends
    /// as soon as its start leaves some out, instead of using its whole budget.
    pub attempt: bool,
}

impl Default for Options<'_> {
    fn default() -> Self {
        Self {
            seconds: 60.0,
            seed: 0,
            quick_start: false,
            warm_fraction: 0.1,
            compress_fraction: 0.25,
            window: 12,
            timing: Timing::Wall,
            time_limit: None,
            first_look: false,
            first_layout_seconds: 5.0,
            stop: None,
            attempt: false,
        }
    }
}

impl Options<'_> {
    /// Refuse budgets no search can have.
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.seconds > 0.0 && self.seconds <= 300.0,
            "the search time has to be more than 0 and at most 300 seconds"
        );
        ensure!(self.window >= 1, "the window needs at least one sheet");
        let limit = self.real_limit();
        ensure!(
            limit >= self.seconds && limit <= 3600.0,
            "the time limit must be between the budget and 3600 seconds"
        );
        Ok(())
    }

    fn real_limit(&self) -> f64 {
        match self.timing {
            Timing::Work => self.time_limit.unwrap_or(self.seconds),
            Timing::Wall => self.seconds,
        }
    }
}

/// The budget ended before every part had a place.
#[derive(Debug)]
pub struct Incomplete {
    pub seconds: f64,
    /// The best layout found. It keeps every rule but one: its validation lists
    /// the parts it does not hold, so it is not valid.
    pub found: Box<SheetResult>,
    /// The sheets that are full, when they are all there are and time was left.
    pub full: Option<&'static str>,
}

impl Incomplete {
    /// This error, or that the search was stopped before every part had a place.
    pub(crate) fn or_stopped(self, stop: Option<&Stop>) -> anyhow::Error {
        let error = anyhow::Error::from(self);
        match stop.is_some_and(Stop::is_stopped) {
            true => error.context(Interrupted(StopReason::Cancelled)),
            false => error,
        }
    }

    pub(crate) fn out_of_time(seconds: f64) -> String {
        format!(
            "could not place every part in {seconds} s: allow more time, more sheets or fewer parts"
        )
    }

    pub(crate) fn full(sheets: &str) -> String {
        format!(
            "not every part fits on {sheets}, and no further sheet is allowed: raise a sheet \
             count, keep fewer parts or ask for fewer copies"
        )
    }
}

impl std::fmt::Display for Incomplete {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&match self.full {
            Some(sheets) => Self::full(sheets),
            None => Self::out_of_time(self.seconds),
        })
    }
}

impl std::error::Error for Incomplete {}

/// The budget ended before a first layout: an [`Interrupted`] search, with the time
/// it was given.
#[derive(Debug)]
pub struct NoLayout {
    pub seconds: f64,
}

impl std::fmt::Display for NoLayout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "no complete layout within {} s: these parts are many or detailed, or the computer is \
             busy; allow more time",
            self.seconds
        )
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Progress {
    pub elapsed_seconds: f64,
    pub stage: &'static str,
    pub sheets: usize,
    pub material: f64,
}

#[derive(Debug, Default, Serialize)]
pub struct Stats {
    pub direct_insertions: u64,
    pub separated_insertions: u64,
    pub failed_insertions: u64,
    pub ejections: u64,
    pub ejection_moves: u64,
    pub eliminated_sheets: u64,
    pub compressions: u64,
    pub rejected_layouts: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub common_line_moves: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

#[derive(Debug, Serialize)]
pub struct SheetResult {
    pub algorithm: &'static str,
    pub seed: u64,
    pub seconds: f64,
    pub warm_start: Metrics,
    /// Why the separator was skipped; the general search then used the budget.
    pub unsupported: Option<String>,
    /// Parts placed inside the holes of other parts before the search.
    pub riders: u32,
    pub layout: Layout,
    pub validation: Report,
    pub history: Vec<Progress>,
    pub stats: Stats,
    pub accepted_at_seconds: f64,
    pub elapsed_seconds: f64,
    /// Charged deterministic work units, and whether a work budget finished
    /// before the real-time limit (wall-clock runs are never repeatable).
    pub work: f64,
    pub counts: crate::clock::Counts,
    pub repeatable: bool,
    /// The time ended before every part had been tried, so a fill can lack parts
    /// that would still fit.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cut_short: bool,
}

impl SheetResult {
    /// A result of these options that no search made: an empty layout, or one that
    /// was given.
    pub(crate) fn without_search(
        options: Options,
        layout: Layout,
        validation: Report,
        metrics: Metrics,
    ) -> Self {
        Self {
            algorithm: "none",
            seed: options.seed,
            seconds: options.seconds,
            warm_start: metrics,
            unsupported: None,
            riders: 0,
            layout,
            validation,
            history: vec![],
            stats: Stats::default(),
            accepted_at_seconds: 0.0,
            elapsed_seconds: 0.0,
            work: 0.0,
            counts: Default::default(),
            repeatable: options.timing == Timing::Work,
            cut_short: false,
        }
    }
}

/// Two-dimensional affine map `p -> m p + t` in f64.
#[derive(Clone, Copy, Debug)]
struct Affine {
    m: [[f64; 2]; 2],
    t: [f64; 2],
}

impl Affine {
    fn translation(t: [f64; 2]) -> Self {
        Self {
            m: [[1.0, 0.0], [0.0, 1.0]],
            t,
        }
    }

    /// `next` applied after `self`.
    fn then(self, next: Self) -> Self {
        let m = |r: usize, c: usize| next.m[r][0] * self.m[0][c] + next.m[r][1] * self.m[1][c];
        let t = |r: usize| next.m[r][0] * self.t[0] + next.m[r][1] * self.t[1] + next.t[r];
        Self {
            m: [[m(0, 0), m(0, 1)], [m(1, 0), m(1, 1)]],
            t: [t(0), t(1)],
        }
    }

    fn apply(&self, p: [f64; 2]) -> [f64; 2] {
        [
            self.m[0][0] * p[0] + self.m[0][1] * p[1] + self.t[0],
            self.m[1][0] * p[0] + self.m[1][1] * p[1] + self.t[1],
        ]
    }

    fn reflected(&self) -> bool {
        self.m[0][0] * self.m[1][1] - self.m[0][1] * self.m[1][0] < 0.0
    }

    /// Jagua: optional reflection across X, then rotation, then translation.
    fn jagua(dt: &DTransformation) -> Self {
        let (s, c) = f64::from(dt.rotation()).sin_cos();
        let (x, y) = dt.translation();
        Self {
            m: if dt.reflected {
                [[c, s], [s, -c]]
            } else {
                [[c, -s], [s, c]]
            },
            t: [f64::from(x), f64::from(y)],
        }
    }

    /// Our contract: optional reflection across Y, then rotation, then translation.
    fn contract(rt: &RigidTransform) -> Self {
        let (s, c) = rt.rotation_radians.sin_cos();
        Self {
            m: if rt.mirrored {
                [[-c, -s], [-s, c]]
            } else {
                [[c, -s], [s, c]]
            },
            t: rt.translation,
        }
    }
}

fn circular_distance(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(std::f64::consts::TAU);
    d.min(std::f64::consts::TAU - d)
}

/// The one sheet size of a job as a strip whose walls keep the edge clearance.
struct Strip {
    height: f64,
    full: f64,
    /// Jagua's minimum separation: items inflate and strips deflate by half.
    separation: f64,
    expand: f64,
}

impl Strip {
    fn of(job: &Job) -> Self {
        let stock = &job.stocks[0];
        let guard = conversion_guard(job);
        // Jagua inflates items and deflates the strip by half the separation.
        // The separation covers the losses of that inflation as the
        // constructor's does. The strip rectangle is then expanded or shrunk
        // so the real edge gap still covers the requested edge clearance.
        let separation = engine_separation(job, job.clearance);
        let expand =
            (job.clearance + guard) / 2.0 + separation / 2.0 - (job.edge_clearance + guard);
        let m = stock.margins;
        Self {
            height: stock.width - m.left - m.right + 2.0 * expand,
            full: stock.height - m.bottom - m.top + 2.0 * expand,
            separation,
            expand,
        }
    }
}

/// The job translated into one fixed-width strip per sheet.
struct Model<'a> {
    job: &'a Job,
    instance: SPInstance,
    full_width: f32,
    /// Jagua's minimum separation: items inflate and strips deflate by half.
    separation: f32,
    frame: Affine,
    inverse: Affine,
    /// Per internal item: original coordinates to jagua's centred shape.
    pre: Vec<Affine>,
    part: Vec<usize>,
    /// Stock defects as outer contours in one sheet's strip frame.
    defects: Vec<Vec<(f32, f32)>>,
}

impl<'a> Model<'a> {
    /// Whether the separator works on such a job, which takes no time to find out.
    /// Parts that it cannot use make [`new`](Self::new) fail later; the constructor
    /// imports the same outlines in much the same way, so its layout comes first.
    fn check(job: &Job) -> Result<()> {
        ensure!(
            job.mode == Mode::All,
            "sheet separation supports all-parts jobs"
        );
        ensure!(
            job.stocks.len() == 1 && job.stocks[0].outline.is_empty(),
            "sheet separation supports one rectangular stock size"
        );
        // Defects become inflated container holes, which keep the part
        // clearance; a larger edge clearance would need offset defects.
        ensure!(
            job.stocks[0].defects.is_empty() || job.edge_clearance <= job.clearance,
            "sheet separation keeps defect clearance only up to the part clearance"
        );
        let Strip {
            height,
            full,
            separation,
            ..
        } = Strip::of(job);
        ensure!(
            height > separation && full > separation,
            "sheet margins and clearances leave no usable area"
        );
        for part in &job.parts {
            if let Rotations::Step { degrees } = &part.rotations {
                let count = (360.0 / degrees).ceil();
                ensure!(count <= 65536.0, "rotation step exceeds 65,536 angles");
            }
        }
        Ok(())
    }

    /// Import every part. For detailed or very thin ones this takes much longer
    /// than a first layout.
    fn new(job: &'a Job) -> Result<Self> {
        Self::check(job)?;
        #[cfg(test)]
        tests::MODELS.set(tests::MODELS.get() + 1);
        let stock = &job.stocks[0];
        let m = stock.margins;
        let Strip {
            height,
            full,
            separation,
            expand,
        } = Strip::of(job);
        let (a, b) = (m.bottom - expand, stock.width - m.right + expand);
        let frame = Affine {
            m: [[0.0, 1.0], [-1.0, 0.0]],
            t: [-a, b],
        };
        let inverse = Affine {
            m: [[0.0, -1.0], [1.0, 0.0]],
            t: [b, a],
        };
        let mut items = vec![];
        for (id, part) in job.parts.iter().enumerate() {
            let mut points: Vec<[f64; 2]> = proxy_points(part);
            points.dedup();
            if points.len() > 1 && points.first() == points.last() {
                points.pop();
            }
            let shift = |degrees: &[f64]| degrees.iter().map(|d| d - 90.0).collect::<Vec<_>>();
            let rotation = match &part.rotations {
                Rotations::Free => json!({"mode":"continuous"}),
                Rotations::List { degrees } => json!({"mode":"discrete","angles":shift(degrees)}),
                Rotations::Step { degrees } => {
                    let count = (360.0 / degrees).ceil();
                    let all: Vec<_> = (0..count as u32).map(|i| f64::from(i) * degrees).collect();
                    json!({"mode":"discrete","angles":shift(&all)})
                }
            };
            // A Y-axis mirror in sheet coordinates is a reflection across the
            // strip's 90-degree axis after the frame rotation.
            items.push(json!({"id":id,"demand":part.quantity,
                "shape":{"type":"simple_polygon","data":points},
                "orientation":{"rotation":rotation,
                    "reflection_axes":if part.allow_mirror {vec![90.0]} else {vec![]}},
                "min_quality":null}));
        }
        let ext: io::ext_repr::ExtSPInstance = serde_json::from_value(json!({
            "name": job.name, "min_item_separation": separation,
            "strip_height": height, "items": items}))?;
        let config = DEFAULT_SPARROW_CONFIG;
        // Simplification would inflate shapes beyond the warm start's clearances.
        let simplify = std::env::var_os("NESTBOLT_SIMPLIFY").is_some();
        let importer = Importer::new(
            config.cde_config,
            config.poly_simpl_tolerance.filter(|_| simplify),
            config.narrow_concavity_cutoff_ratio.filter(|_| simplify),
        );
        let instance = io::import_instance(&importer, &ext)?;
        let mut pre = vec![];
        let mut part = vec![];
        for (item, _) in &instance.items {
            let p = item.shape_orig().pre_transform;
            ensure!(
                p.rotation() == 0.0 && !p.reflected,
                "unexpected pre-transform"
            );
            let (x, y) = p.translation();
            pre.push(Affine::translation([f64::from(x), f64::from(y)]));
            part.push(usize::try_from(item.external_id())?);
        }
        let defects = stock
            .defects
            .iter()
            .map(|d| {
                d.outer
                    .iter()
                    .map(|&[x, y]| {
                        let [u, v] = frame.apply([x, y]);
                        (u as f32, v as f32)
                    })
                    .collect()
            })
            .collect();
        Ok(Self {
            job,
            instance,
            defects,
            full_width: full as f32,
            separation: separation as f32,
            frame,
            inverse,
            pre,
            part,
        })
    }

    fn empty_sheet(&self) -> Result<SPProblem> {
        let mut problem = SPProblem::new(self.instance.clone())?;
        problem.change_strip_width(self.full_width)?;
        Ok(problem)
    }

    fn external(&self, item: usize, dt: &DTransformation) -> RigidTransform {
        let g = self.pre[item].then(Affine::jagua(dt)).then(self.inverse);
        let mirrored = g.reflected();
        let mut angle = if mirrored {
            (-g.m[1][0]).atan2(-g.m[0][0])
        } else {
            g.m[1][0].atan2(g.m[0][0])
        }
        .rem_euclid(std::f64::consts::TAU);
        let allowed: Vec<f64> = match &self.job.parts[self.part[item]].rotations {
            Rotations::Free => vec![],
            Rotations::List { degrees } => degrees.iter().map(|d| d.to_radians()).collect(),
            Rotations::Step { degrees } => (0..(360.0 / degrees).ceil() as u32)
                .map(|i| (f64::from(i) * degrees).to_radians())
                .collect(),
        };
        if let Some(&exact) = allowed
            .iter()
            .min_by(|a, b| circular_distance(**a, angle).total_cmp(&circular_distance(**b, angle)))
            && circular_distance(exact, angle) < 1e-3
        {
            angle = exact;
        }
        RigidTransform {
            translation: g.t,
            rotation_radians: angle,
            mirrored,
        }
    }

    fn internal(&self, item: usize, rt: &RigidTransform) -> DTransformation {
        let pre = self.pre[item];
        let undo = Affine::translation([-pre.t[0], -pre.t[1]]);
        let g = undo.then(Affine::contract(rt)).then(self.frame);
        let reflected = g.reflected();
        let mut rotation = g.m[1][0].atan2(g.m[0][0]) as f32;
        let orientations = self.instance.item(item).allowed_orientations();
        let range = if reflected {
            orientations.rotations_after_reflection()
        } else {
            Some(orientations.rotations())
        };
        match range {
            Some(RotationRange::Discrete(angles)) => {
                if let Some(&exact) = angles.iter().min_by(|a, b| {
                    circular_distance(f64::from(**a), f64::from(rotation))
                        .total_cmp(&circular_distance(f64::from(**b), f64::from(rotation)))
                }) {
                    rotation = exact;
                }
            }
            Some(RotationRange::None) => rotation = 0.0,
            _ => {}
        }
        DTransformation::new(rotation, (g.t[0] as f32, g.t[1] as f32)).with_reflection(reflected)
    }

    fn item_of_part(&self, part: usize) -> Option<usize> {
        self.part.iter().position(|&p| p == part)
    }

    fn sheets_of(&self, layout: &Layout) -> Result<Vec<SPProblem>> {
        let mut sheets = vec![];
        for sheet in &layout.sheets {
            let mut problem = self.empty_sheet()?;
            for p in layout.placements.iter().filter(|p| p.sheet_id == sheet.id) {
                let part = self
                    .job
                    .parts
                    .iter()
                    .position(|part| part.id == p.part_id)
                    .context("unknown part")?;
                let item = self.item_of_part(part).context("part without demand")?;
                problem.place_item(SPPlacement {
                    item_idx: item,
                    d_transf: self.internal(item, &p.transform),
                });
            }
            sheets.push(problem);
        }
        Ok(sheets)
    }

    fn to_layout(&self, sheets: &[SPProblem]) -> Layout {
        let mut layout = Layout {
            version: 1,
            units: self.job.units,
            sheets: vec![],
            placements: vec![],
        };
        let mut copies = vec![0_u32; self.job.parts.len()];
        for (index, problem) in sheets.iter().enumerate() {
            if problem.layout().placed_items().is_empty() {
                continue;
            }
            let id = format!("sheet-{index}");
            layout.sheets.push(Sheet {
                id: id.clone(),
                stock_id: self.job.stocks[0].id.clone(),
            });
            for (_, placed) in problem.layout().placed_items() {
                let item = placed.item().idx();
                let part = self.part[item];
                layout.placements.push(Placement {
                    part_id: self.job.parts[part].id.clone(),
                    copy_index: copies[part],
                    sheet_id: id.clone(),
                    transform: self.external(item, &placed.d_transf()),
                });
                copies[part] += 1;
            }
        }
        layout
    }
}

fn placed_area(problem: &SPProblem) -> f32 {
    problem
        .layout()
        .placed_items()
        .values()
        .map(|p| p.item().area())
        .sum()
}

fn better(candidate: &Metrics, incumbent: &Metrics) -> bool {
    candidate.sheets_used < incumbent.sheets_used
        || (candidate.sheets_used == incumbent.sheets_used
            && candidate.material_area < incumbent.material_area)
}

struct Search<'a, 'm, F> {
    model: &'m Model<'a>,
    rng: Xoshiro256PlusPlus,
    clock: Clock,
    best: (Layout, Report, f64),
    history: Vec<Progress>,
    stats: Stats,
    progress: F,
    /// Longest observed independent check (wall seconds), reserved before
    /// every wall-clock deadline.
    check_cost: f64,
    /// Minimum clock spacing of intermediate checks; removals are checked at once.
    check_every: f64,
}

impl<F: FnMut(&Progress, &dyn Fn() -> Option<Layout>)> Search<'_, '_, F> {
    fn metrics(&self) -> &Metrics {
        self.best.1.metrics.as_ref().expect("valid incumbent")
    }

    /// Validate the current state independently and keep it only if better.
    /// The latest instant at which search may start another step and still
    /// finish an independent check before `until`.
    fn last_step(&self, until: f64) -> f64 {
        match self.clock.timing() {
            Timing::Wall => until - self.check_cost * 1.5,
            Timing::Work => until,
        }
    }

    fn deadline(&self, at: f64) -> Deadline {
        Deadline {
            clock: self.clock.clone(),
            at,
        }
    }

    fn accept(&mut self, sheets: &[SPProblem], stage: &'static str) -> Result<bool> {
        let layout = self.model.to_layout(sheets);
        self.accept_layout(layout, stage)
    }

    /// Validate a layout of the whole job independently and keep it if better.
    fn accept_layout(&mut self, layout: Layout, stage: &'static str) -> Result<bool> {
        let started = Instant::now();
        let report = validate(self.model.job, &layout)?;
        self.clock.validated(self.model.job, &layout);
        self.check_cost = self.check_cost.max(started.elapsed().as_secs_f64());
        if !report.valid {
            if std::env::var_os("NESTBOLT_DEBUG").is_some() {
                eprintln!(
                    "debug reject {stage}: {:?}",
                    &report.violations[..report.violations.len().min(6)]
                );
            }
            self.stats.rejected_layouts += 1;
            return Ok(false);
        }
        let metrics = report.metrics.as_ref().expect("valid layout has metrics");
        if std::env::var_os("NESTBOLT_DEBUG").is_some() {
            eprintln!(
                "debug accept {stage}: candidate {} sheets {} vs best {}",
                metrics.normalized_material,
                metrics.sheets_used,
                self.metrics().normalized_material
            );
        }
        if !better(metrics, self.metrics()) {
            return Ok(false);
        }
        let elapsed = self.clock.elapsed();
        let progress = Progress {
            elapsed_seconds: elapsed,
            stage,
            sheets: metrics.sheets_used,
            material: metrics.normalized_material,
        };
        (self.progress)(&progress, &|| Some(layout.clone()));
        self.history.push(progress);
        self.best = (layout, report, elapsed);
        Ok(true)
    }
}

fn least_filled(sheets: &[SPProblem]) -> Option<usize> {
    (0..sheets.len()).min_by(|&a, &b| placed_area(&sheets[a]).total_cmp(&placed_area(&sheets[b])))
}

/// Warm-start from deterministic repacking, then remove sheets and shorten the
/// last one with Sparrow's separator. Jobs outside the separator's model (mixed
/// stock, remnants, defects, fill modes) keep the general repacking search for
/// the whole budget and report why; a one-design `fill_area` on a one-sheet
/// stock takes the count search in `fill_count` instead.
pub fn optimize(
    job: &Job,
    options: Options,
    progress: impl FnMut(&Progress, &dyn Fn() -> Option<Layout>),
) -> Result<SheetResult> {
    optimize_with_part_in_hole(job, options, true, progress)
}

/// Common-line mode reserves every hole and therefore skips the rider pre-pass.
/// The ordinary entry point retains its original behavior and budgets.
pub fn optimize_with_part_in_hole(
    job: &Job,
    options: Options,
    allow_part_in_hole: bool,
    progress: impl FnMut(&Progress, &dyn Fn() -> Option<Layout>),
) -> Result<SheetResult> {
    optimize_with_areas(job, options, allow_part_in_hole, None, None, progress)
}

/// Search reserved cutting envelopes while valuing the original material.
/// Jobs must differ only in geometry; each envelope must contain its original
/// part. Placed area/utilization use original parts. Stock use and offcuts keep
/// the complete collision envelope, including lead strokes and pierce space.
pub fn optimize_with_material(
    collision: &Job,
    material: &Job,
    options: Options,
    allow_part_in_hole: bool,
    progress: impl FnMut(&Progress, &dyn Fn() -> Option<Layout>),
) -> Result<SheetResult> {
    let areas = crate::scoring::MaterialAreas::new(material, collision)?;
    optimize_with_areas(
        collision,
        options,
        allow_part_in_hole,
        Some(&areas),
        None,
        progress,
    )
}

/// Opt-in cutting placement cost; the ordinary solver and its defaults are unchanged.
pub(crate) fn optimize_with_common_bonus(
    collision: &Job,
    bonus: &crate::common_line::search::Bonus<'_>,
    options: Options,
    progress: impl FnMut(&Progress, &dyn Fn() -> Option<Layout>),
) -> Result<SheetResult> {
    let areas = crate::scoring::MaterialAreas::new(bonus.job, collision)?;
    optimize_with_areas(
        collision,
        options,
        bonus.options.allow_part_in_hole,
        Some(&areas),
        Some(bonus),
        progress,
    )
}

fn optimize_with_areas(
    job: &Job,
    options: Options,
    allow_part_in_hole: bool,
    material: Option<&crate::scoring::MaterialAreas>,
    bonus: Option<&crate::common_line::search::Bonus<'_>>,
    progress: impl FnMut(&Progress, &dyn Fn() -> Option<Layout>),
) -> Result<SheetResult> {
    optimize_with_areas_switched(
        job,
        options,
        allow_part_in_hole,
        material,
        bonus,
        true,
        progress,
    )
}

/// One pass of the constructor on the ungrouped job, reported when it is valid.
/// The search starts afresh and falls back on it only when it finds no layout of
/// every part itself, so a pass that fails or runs out of time is no error.
fn first_look(
    job: &Job,
    options: Options,
    clock: &Clock,
    until: f64,
    progress: &mut impl FnMut(&Progress, &dyn Fn() -> Option<Layout>),
) -> Option<SheetResult> {
    let Ok(look) = warm_start(
        job,
        options.seed,
        clock,
        0.0,
        until,
        options.seconds,
        None,
        Fit::Require,
    ) else {
        return None;
    };
    if let (true, true, Some(metrics)) = (
        look.best.complete,
        look.validation.valid,
        &look.validation.metrics,
    ) {
        let shown = Progress {
            elapsed_seconds: clock.elapsed(),
            stage: "look",
            sheets: metrics.sheets_used,
            material: metrics.normalized_material,
        };
        progress(&shown, &|| Some(look.best.layout.clone()));
        return Some(SheetResult {
            history: vec![shown],
            ..start_result(
                options,
                clock,
                metrics.clone(),
                look.best.layout,
                look.validation,
            )
        });
    }
    None
}

/// The result of a start that no search improved.
fn start_result(
    options: Options,
    clock: &Clock,
    warm_start: Metrics,
    layout: Layout,
    validation: Report,
) -> SheetResult {
    let elapsed = clock.elapsed();
    SheetResult {
        algorithm: "nestbolt-sheet-separator-v1",
        seed: options.seed,
        seconds: options.seconds,
        warm_start,
        unsupported: None,
        riders: 0,
        layout,
        validation,
        history: vec![],
        stats: Stats::default(),
        accepted_at_seconds: elapsed,
        elapsed_seconds: elapsed,
        work: 0.0,
        counts: Default::default(),
        repeatable: false,
        cut_short: false,
    }
}

/// The stage of a warm start's first complete layout, reported when it is found
/// rather than when the warm start ends, usually a tenth of the budget later. The
/// search has already checked it and charged for that, so results do not change.
pub(crate) const FIRST: &str = "first";
/// The stages of layouts shown before the first search result.
pub const QUICK_STAGES: [&str; 2] = ["look", FIRST];

fn report_first(
    clock: &Clock,
    layout: &Layout,
    metrics: &Metrics,
    progress: &mut (impl FnMut(&Progress, &dyn Fn() -> Option<Layout>) + ?Sized),
) {
    let elapsed_seconds = clock.now();
    // An empty fill shows nothing, and past the real-time limit there is no search time.
    if layout.placements.is_empty() || !elapsed_seconds.is_finite() {
        return;
    }
    let shown = Progress {
        elapsed_seconds,
        stage: FIRST,
        sheets: metrics.sheets_used,
        material: metrics.normalized_material,
    };
    progress(&shown, &|| Some(layout.clone()));
}

/// Tells developers who set `NESTBOLT_DEBUG` when a phase of the search ended.
fn debug_phase(name: &str, clock: &Clock) {
    if std::env::var_os("NESTBOLT_DEBUG").is_some() {
        let (real, now) = (clock.real(), clock.now());
        eprintln!("debug phase {name}: real {real:.2} clock {now:.2}");
    }
}

fn optimize_with_areas_switched(
    job: &Job,
    options: Options,
    allow_part_in_hole: bool,
    material: Option<&crate::scoring::MaterialAreas>,
    bonus: Option<&crate::common_line::search::Bonus<'_>>,
    fill_count: bool,
    mut progress: impl FnMut(&Progress, &dyn Fn() -> Option<Layout>),
) -> Result<SheetResult> {
    options.validate()?;
    let started = Instant::now();
    let clock = Clock::stoppable(options.timing, options.real_limit(), options.stop);
    // A work budget aims to finish within the real limit on the reference machine.
    let budget = match options.timing {
        Timing::Wall => options.seconds,
        Timing::Work => options.seconds * WORK_SHARE,
    };
    let mut looked = 0.0;
    let mut look = None;
    if options.first_look
        && options.timing == Timing::Wall
        && allow_part_in_hole
        && bonus.is_none()
        && crate::holes::has_hosts(job)
    {
        look = first_look(job, options, &clock, budget * LOOK_SHARE, &mut progress);
        looked = clock.now();
    }
    // Part-in-part first: filled hosts become rigid groups for the search. The
    // pre-pass stops early once every host is filled; this caps slow ones.
    let grouped = if allow_part_in_hole {
        crate::holes::group(job, &clock, looked + budget * HOLE_SHARE, options.seed)?
    } else {
        crate::holes::Grouped::identity(job)
    };
    debug_phase("group", &clock);
    // Improved layouts are offered to the caller lazily, with riders expanded,
    // so callers that only log progress pay nothing.
    let shown = look.as_ref().map(|look| look.history[0].material);
    let mut live = |p: &Progress, layout: &dyn Fn() -> Option<Layout>| {
        // After a first look, only a better first layout is news.
        if p.stage == FIRST && shown.is_some_and(|shown| p.material >= shown) {
            return;
        }
        progress(p, &|| {
            let layout = layout()?;
            if grouped.riders_placed > 0 {
                grouped.expand(job, &layout).ok()
            } else {
                Some(layout)
            }
        })
    };
    // All-parts ranking only uses stock consumption, so grouped rider IDs do
    // not need material scores. Fill modes never create rider groups.
    let fill_material = if job.mode == Mode::All {
        None
    } else {
        material
    };
    let search_budget = if bonus.is_some() {
        budget * 0.9
    } else {
        budget
    };
    let searched = if fill_count && bonus.is_none() && fill_count::eligible(&grouped.job) {
        fill_count::optimize(
            &grouped.job,
            options,
            &clock,
            search_budget,
            fill_material,
            live,
        )
    } else {
        optimize_job(
            &grouped.job,
            options,
            &clock,
            search_budget,
            fill_material,
            &mut live,
        )
    };
    let out_of_time = match &searched {
        Ok(result) => !result.validation.valid,
        Err(error) => error.is::<Interrupted>(),
    };
    let mut grouped_layout = None;
    let mut result = if out_of_time && let Some(look) = look {
        // The first look has a place for every part, so it is the result.
        look
    } else {
        let mut result = searched.map_err(|mut error| {
            // A filled host that fits no sheet is named by its own id.
            if let Some(unfit) = error.downcast_mut::<crate::construct::Unfit>()
                && let Some(id) = grouped.host_id(job, &unfit.part)
            {
                unfit.part = id.to_owned();
            }
            // More time was not what it lacked.
            if clock.stopped() && error.is::<Interrupted>() {
                return Interrupted(StopReason::Cancelled).into();
            }
            error
        })?;
        if grouped.riders_placed > 0 {
            let expanded = grouped.expand(job, &result.layout)?;
            // Every one of them, unless the layout lacks parts.
            result.riders = (expanded.placements.len() - result.layout.placements.len()) as u32;
            let validation = validate(job, &expanded)?;
            ensure!(
                validation.valid
                    || !result.validation.valid && validate(&without_quota(job), &expanded)?.valid,
                "expanded part-in-part layout failed independent validation: {:?}",
                validation.violations
            );
            let previous = std::mem::replace(&mut result.layout, expanded);
            if bonus.is_some() {
                grouped_layout = Some(previous);
            }
            result.validation = validation;
        }
        result
    };
    debug_phase("search", &clock);
    // Cutting edges and layout ownership use the original, expanded part copies.
    if let Some(bonus) = bonus {
        bonus.refine(
            job,
            grouped_layout.as_ref().map(|l| (&grouped, l)),
            &mut result,
            &clock,
            budget,
            &mut progress,
        )?;
    }
    if let Some(material) = material {
        material.apply(&result.layout, &mut result.validation)?;
        if job.mode == Mode::All {
            material.apply_complete(&mut result.warm_start);
        }
    }
    result.elapsed_seconds = started.elapsed().as_secs_f64();
    result.work = clock.work();
    result.counts = clock.counts();
    result.repeatable = options.timing == Timing::Work && !clock.hit_hard_limit();
    if !result.validation.valid {
        let incomplete = Incomplete {
            seconds: options.seconds,
            found: Box::new(result),
            full: None,
        };
        return Err(incomplete.or_stopped(options.stop));
    }
    Ok(result)
}

/// Largest share of the budget for the part-in-part pre-pass.
pub const HOLE_SHARE: f64 = 0.2;
/// The most of a budget the first look may take.
const LOOK_SHARE: f64 = 0.1;
/// Share of a repeatable budget's seconds converted to work, leaving headroom
/// below the real limit on the reference machine.
pub const WORK_SHARE: f64 = 0.5;
/// Constructor collision checks per reference second, for repeatable warm starts.
pub const CHECKS_PER_SECOND: f64 = 2.0e6;
/// Share of the budget for bounding-rectangle packing, and its reference speed.
pub const RECT_SHARE: f64 = 0.03;
pub const RECT_OPERATIONS_PER_SECOND: f64 = 2.0e8;

/// The job without the rule that every part is placed. A layout that passes this
/// check keeps every other rule, and gets metrics.
pub(crate) fn without_quota(job: &Job) -> Job {
    Job {
        mode: Mode::FillArea,
        ..job.clone()
    }
}

/// The fullest `count` sheets of a layout, the parts that take most area first,
/// with sheets and copies numbered from zero.
fn fullest_sheets(job: &Job, layout: &Layout, count: usize) -> Layout {
    let areas: std::collections::HashMap<&str, f64> = job
        .parts
        .iter()
        .map(|p| (p.id.as_str(), crate::curves::part_area(p)))
        .collect();
    let mut sheets: Vec<_> = layout
        .sheets
        .iter()
        .map(|sheet| {
            let on_it = layout.placements.iter().filter(|p| p.sheet_id == sheet.id);
            let covered: f64 = on_it.map(|p| areas[p.part_id.as_str()]).sum();
            (covered, sheet)
        })
        .collect();
    sheets.sort_by(|a, b| b.0.total_cmp(&a.0));
    sheets.truncate(count);
    let mut kept = Layout {
        sheets: vec![],
        placements: vec![],
        ..layout.clone()
    };
    let mut copies = std::collections::HashMap::<&str, u32>::new();
    for (index, (_, sheet)) in sheets.into_iter().enumerate() {
        let id = format!("sheet-{index}");
        for p in layout.placements.iter().filter(|p| p.sheet_id == sheet.id) {
            let copy = copies.entry(p.part_id.as_str()).or_default();
            kept.placements.push(Placement {
                copy_index: *copy,
                sheet_id: id.clone(),
                ..p.clone()
            });
            *copy += 1;
        }
        kept.sheets.push(Sheet {
            id,
            stock_id: sheet.stock_id.clone(),
        });
    }
    kept
}

/// Told of every step, with a way to the layout that it has reached.
type OnProgress<'a> = dyn FnMut(&Progress, &dyn Fn() -> Option<Layout>) + 'a;

/// Not every part fits on the sheets there are, as far as the start of the search
/// found. On one plain sheet size it searches on with more sheets than there are,
/// since removing sheets from such a layout packs far more tightly than building
/// a new one does. A result that still needs too many keeps its fullest sheets,
/// or the start's own best layout when that covers more.
fn search_beyond_the_count(
    job: &Job,
    start: Layout,
    options: Options,
    clock: &Clock,
    budget: f64,
    material: Option<&crate::scoring::MaterialAreas>,
    progress: &mut OnProgress,
) -> Result<SheetResult> {
    let count = job.stocks[0].count.unwrap_or(u32::MAX) as usize;
    let mut open = job.clone();
    open.stocks[0].count = None;
    let found = optimize_job(&open, options, clock, budget, material, &mut |p, layout| {
        if p.sheets <= count {
            progress(p, layout);
        }
    });
    let mut result = match found {
        Ok(found) if found.validation.valid => found,
        // Out of time before a first layout of its own.
        Ok(_) => return missing_some(job, start, options, clock),
        Err(error) if error.is::<Interrupted>() => {
            return missing_some(job, start, options, clock);
        }
        Err(error) => return Err(error),
    };
    result.history.retain(|p| p.sheets <= count);
    if result.layout.sheets.len() <= count {
        result.validation = validate(job, &result.layout)?;
        ensure!(
            result.validation.valid,
            "the layout failed the check with the sheets given: {:?}",
            result.validation.violations
        );
        return Ok(result);
    }
    let covered = |layout: &Layout| -> f64 {
        let area = |id: &str| job.parts.iter().find(|p| p.id == id);
        let placed = layout.placements.iter().filter_map(|p| area(&p.part_id));
        placed.map(crate::curves::part_area).sum()
    };
    let fullest = fullest_sheets(job, &result.layout, count);
    let layout = if covered(&start) > covered(&fullest) {
        start
    } else {
        fullest
    };
    let partial = missing_some(job, layout, options, clock)?;
    Ok(SheetResult {
        layout: partial.layout,
        validation: partial.validation,
        warm_start: partial.warm_start,
        accepted_at_seconds: partial.accepted_at_seconds,
        ..result
    })
}

/// The result of a search that found no room for every part. Its validation is
/// the job's own, which lists the missing parts, so it is not a valid one.
fn missing_some(job: &Job, layout: Layout, options: Options, clock: &Clock) -> Result<SheetResult> {
    let rest = validate(&without_quota(job), &layout)?;
    let metrics = rest.metrics.filter(|_| rest.valid);
    let metrics = metrics.context("an incomplete layout failed independent validation")?;
    let validation = validate(job, &layout)?;
    Ok(start_result(options, clock, metrics, layout, validation))
}

/// Search one job. A result that is not valid lacks parts, and nothing else.
fn optimize_job(
    job: &Job,
    options: Options,
    clock: &Clock,
    budget: f64,
    material: Option<&crate::scoring::MaterialAreas>,
    progress: &mut OnProgress,
) -> Result<SheetResult> {
    let finish = match clock.timing() {
        Timing::Wall => budget - 0.25,
        Timing::Work => budget,
    };
    // The separator's model waits until there is a complete layout: with little
    // time, or on a busy computer, there would otherwise be neither.
    let separable = Model::check(job);
    let mut model = None;
    // Several stock sizes or remnant outlines: the separator then works on the
    // one rectangular size the warm start used, a sub-job whose layouts stay
    // valid for the whole job.
    let restrictable = separable.is_err()
        && job.stocks.len() > 1
        && job
            .stocks
            .iter()
            .any(|s| Model::check(&single_stock(job, s)).is_ok());
    let warm_until = if separable.is_ok() || restrictable {
        budget * options.warm_fraction
    } else {
        finish
    };
    // Sparrow's own problem (hole-free parts whose area fits one sheet, one
    // rectangular stock without defects): the first complete repacking is kept as
    // the fallback and unmodified Sparrow gets the rest of the budget, as its
    // own command-line run would. Its layouts count only when they fit the sheet.
    let quick = separable.is_ok() && sparrow_shaped(job) && clock.timing() == Timing::Wall;
    // A part that fits no sheet fails at once, rather than after the warm start.
    let fit = if job.mode == Mode::All {
        Fit::Require
    } else {
        Fit::Scan
    };
    // Parts left out for want of sheets: see `search_beyond_the_count`.
    let beyond = separable.is_ok() && job.stocks[0].count.is_some() && !options.attempt;
    let until = Until {
        first: finish.max(options.first_layout_seconds),
        incomplete: if beyond || options.attempt && clock.timing() == Timing::Work {
            warm_until
        } else {
            finish
        },
        complete: warm_until.min(finish),
    };
    let mut warm = if options.quick_start {
        rectangle_warm_start(job, options.seed, clock, budget)?
    } else {
        None
    };
    let rectangle_started = warm.is_some();
    if warm.is_none() && quick {
        let first = warm_start_reporting(
            job,
            options.seed,
            clock,
            Until {
                incomplete: if beyond { 0.0 } else { finish },
                complete: 0.0,
                ..until
            },
            options.seconds,
            material,
            fit,
            &mut |layout, metrics| {
                report_first(clock, layout, metrics, progress);
                None
            },
        )?;
        // With no time left, a second start would stop before its first layout
        // and hide the parts this one placed.
        if first.best.complete && first.validation.valid || beyond || clock.now() >= finish {
            warm = Some(first);
        }
    }
    let delegated = warm.is_some() && !rectangle_started;
    let warm = match warm {
        Some(warm) => warm,
        None => warm_start_reporting(
            job,
            options.seed,
            clock,
            until,
            options.seconds,
            material,
            fit,
            &mut |layout, metrics| {
                report_first(clock, layout, metrics, progress);
                if separable.is_err() || clock.now() >= finish {
                    return None;
                }
                let made = model.insert(Model::new(job));
                debug_phase("model", clock);
                // Without the separator, all of the time goes to repacking.
                made.is_err().then_some(finish)
            },
        )?,
    };
    if !(warm.best.complete && warm.validation.valid) {
        let start = warm.fuller.unwrap_or(warm.best.layout);
        if beyond && clock.now() < finish {
            return search_beyond_the_count(job, start, options, clock, budget, material, progress);
        }
        return Ok(SheetResult {
            cut_short: warm.cut_short,
            ..missing_some(job, start, options, clock)?
        });
    }
    let mut warm = warm;
    // Packed bounding rectangles suit near-rectangular parts; keep them if better.
    let operations = (budget * RECT_SHARE * RECT_OPERATIONS_PER_SECOND) as u64;
    if let Some((layout, used)) = (!delegated && !rectangle_started)
        .then(|| crate::rects::pack_until(job, options.seed, operations, || clock.stopped()))
        .flatten()
    {
        clock.charge(Work::RectOperation, used as f64);
        let report = validate(job, &layout)?;
        clock.validated(job, &layout);
        if report.valid
            && better(
                report.metrics.as_ref().expect("valid layout has metrics"),
                warm.validation.metrics.as_ref().expect("valid warm start"),
            )
        {
            warm.best.layout = layout;
            warm.validation = report;
        }
    }
    debug_phase("warm", clock);
    // No time is left to improve it, so the best layout so far is the result.
    let now = clock.now();
    if separable.is_ok() && (now.is_infinite() || clock.timing() == Timing::Wall && now >= finish) {
        let metrics = warm.validation.metrics.clone().expect("valid warm start");
        let last = Progress {
            elapsed_seconds: clock.elapsed(),
            stage: "warm",
            sheets: metrics.sheets_used,
            material: metrics.normalized_material,
        };
        progress(&last, &|| Some(warm.best.layout.clone()));
        return Ok(SheetResult {
            history: vec![last],
            ..start_result(options, clock, metrics, warm.best.layout, warm.validation)
        });
    }
    let restricted: Option<Job>;
    // The full job's own warm start, when a single-size start replaced it.
    let mut fallback: Option<(Layout, Report)> = None;
    let model = match separable.and_then(|()| model.unwrap_or_else(|| Model::new(job))) {
        Ok(model) => {
            restricted = None;
            model
        }
        Err(reason) => {
            restricted = if restrictable {
                match single_size_start(job, &warm, options, clock, budget, finish)? {
                    Some((sub, start)) => {
                        if let Some(start) = start {
                            fallback = Some((warm.best.layout.clone(), warm.validation));
                            warm.best.layout = start.best.layout;
                            warm.validation = validate(job, &warm.best.layout)?;
                        }
                        Some(sub)
                    }
                    None => None,
                }
            } else {
                None
            };
            match restricted.as_ref().map(Model::new) {
                Some(Ok(model)) => model,
                _ => {
                    if restrictable && clock.now() < finish {
                        // The warm start mixed sizes: keep repacking instead.
                        let more = warm_start(
                            job,
                            options.seed.wrapping_add(1),
                            clock,
                            finish,
                            finish,
                            options.seconds,
                            material,
                            fit,
                        );
                        // Out of time before its first layout: the one there is stands.
                        let more = match more {
                            Err(error) if error.is::<Interrupted>() => None,
                            other => Some(other?),
                        };
                        if let Some(more) = more
                            && more.best.complete
                            && more.validation.valid
                            && better(
                                more.validation.metrics.as_ref().expect("valid layout"),
                                warm.validation.metrics.as_ref().expect("valid warm start"),
                            )
                        {
                            warm = more;
                        }
                    }
                    let warm_metrics = warm.validation.metrics.clone().expect("valid warm start");
                    let elapsed = clock.elapsed();
                    let general = Progress {
                        elapsed_seconds: elapsed,
                        stage: "general",
                        sheets: warm_metrics.sheets_used,
                        material: warm_metrics.normalized_material,
                    };
                    return Ok(SheetResult {
                        unsupported: Some(reason.to_string()),
                        history: vec![general],
                        cut_short: warm.cut_short,
                        ..start_result(
                            options,
                            clock,
                            warm_metrics,
                            warm.best.layout,
                            warm.validation,
                        )
                    });
                }
            }
        }
    };
    let warm_metrics = warm.validation.metrics.clone().expect("valid warm start");
    // A sub-job normalises material by its own stock; report the whole job's.
    let search_validation = if restricted.is_some() {
        validate(model.job, &warm.best.layout)?
    } else {
        warm.validation
    };
    let scale = warm_metrics.normalized_material
        / search_validation
            .metrics
            .as_ref()
            .expect("valid warm start")
            .normalized_material;
    let elapsed = clock.elapsed();
    let first = Progress {
        elapsed_seconds: elapsed,
        stage: "warm",
        sheets: warm_metrics.sheets_used,
        material: warm_metrics.normalized_material,
    };
    // Offer the warm start at once, so live previews start with a layout.
    progress(&first, &|| Some(warm.best.layout.clone()));
    let mut search = Search {
        model: &model,
        rng: Xoshiro256PlusPlus::seed_from_u64(options.seed),
        clock: clock.clone(),
        best: (warm.best.layout.clone(), search_validation, elapsed),
        history: vec![first],
        stats: Stats::default(),
        progress: |p: &Progress, layout: &dyn Fn() -> Option<Layout>| {
            let scaled = Progress {
                material: p.material * scale,
                ..*p
            };
            progress(&scaled, layout)
        },
        check_cost: 0.0,
        check_every: (options.seconds * 0.1).max(5.0),
    };
    let sheets = model.sheets_of(&warm.best.layout)?;
    // Sparrow's own strip problem, where unmodified Sparrow is the state of the
    // art: it gets the rest of the budget in one run from its own construction
    // (wall clock only: its steps are not charged to repeatable work budgets).
    let mut sheets = Some(sheets);
    if clock.timing() == Timing::Wall && clock.now() >= finish {
        // The first layout took all the time there was: it is the result.
        sheets = None;
    } else if delegated {
        // Sparrow keeps going only once its strip fits the sheet; otherwise our
        // search takes over from the best layout at the checkpoint.
        let now = clock.now();
        if !search.sparrow_single(finish, now + (finish - now) * 0.35)? {
            sheets = Some(model.sheets_of(&search.best.0)?);
        } else {
            sheets = None;
        }
    }
    if let Some(sheets) = sheets {
        search.window_search(sheets, finish, options.compress_fraction, options.window)?;
    }
    let Search {
        best,
        mut history,
        stats,
        ..
    } = search;
    for p in history.iter_mut().skip(1) {
        p.material *= scale;
    }
    let (mut layout, mut validation) = if restricted.is_some() {
        let report = validate(job, &best.0)?;
        ensure!(
            report.valid,
            "single-size search layout failed the whole job's check: {:?}",
            report.violations
        );
        (best.0, report)
    } else {
        (best.0, best.1)
    };
    if let Some((original, report)) = fallback
        && better(
            report.metrics.as_ref().expect("valid warm start"),
            validation.metrics.as_ref().expect("valid layout"),
        )
    {
        (layout, validation) = (original, report);
    }
    Ok(SheetResult {
        algorithm: "nestbolt-sheet-separator-v1",
        seed: options.seed,
        seconds: options.seconds,
        warm_start: warm_metrics,
        unsupported: None,
        riders: 0,
        layout,
        validation,
        history,
        stats,
        accepted_at_seconds: best.2,
        elapsed_seconds: clock.elapsed(),
        work: 0.0,
        counts: Default::default(),
        repeatable: false,
        cut_short: false,
    })
}

/// For several stock sizes: the sub-job of the one rectangular size the
/// separator will search, and a new warm start on it when the full job's warm
/// start mixed sizes (`None` keeps that warm start). Sizes that cannot hold
/// every part by area, or whose start fails, are skipped.
fn single_size_start(
    job: &Job,
    warm: &crate::optimize::SearchResult,
    options: Options,
    clock: &Clock,
    budget: f64,
    finish: f64,
) -> Result<Option<(Job, Option<crate::optimize::SearchResult>)>> {
    if let Some(stock) = used_stock(job, &warm.best.layout)
        && stock.outline.is_empty()
    {
        return Ok(Some((single_stock(job, stock), None)));
    }
    let parts: f64 = job
        .parts
        .iter()
        .map(|p| {
            f64::from(p.quantity)
                * p.geometry
                    .iter()
                    .map(crate::curves::polygon_area)
                    .sum::<f64>()
        })
        .sum();
    let sizes: Vec<_> = job
        .stocks
        .iter()
        .filter(|s| {
            let m = s.margins;
            let usable = (s.width - m.left - m.right) * (s.height - m.bottom - m.top);
            s.outline.is_empty() && s.count.is_none_or(|c| f64::from(c) * usable >= parts)
        })
        .collect();
    let share = budget * options.warm_fraction / sizes.len().max(1) as f64;
    let mut best: Option<(Job, crate::optimize::SearchResult, Metrics)> = None;
    for stock in sizes {
        let sub = single_stock(job, stock);
        let now = clock.now();
        if Model::check(&sub).is_err() || now >= finish {
            continue;
        }
        let Ok(start) = warm_start(
            &sub,
            options.seed,
            clock,
            now + share,
            (now + 2.0 * share).min(finish),
            options.seconds,
            None,
            Fit::Grid,
        ) else {
            continue;
        };
        if !start.best.complete || !start.validation.valid {
            continue;
        }
        let report = validate(job, &start.best.layout)?;
        let Some(metrics) = report.metrics.filter(|_| report.valid) else {
            continue;
        };
        if best.as_ref().is_none_or(|(_, _, b)| better(&metrics, b)) {
            best = Some((sub, start, metrics));
        }
    }
    Ok(best.map(|(sub, start, _)| (sub, Some(start))))
}

/// Hole-free parts whose net area fits one sheet's usable area, on one
/// rectangular stock without defects: the shape of Sparrow's strip problem.
fn sparrow_shaped(job: &Job) -> bool {
    let [stock] = job.stocks.as_slice() else {
        return false;
    };
    let m = stock.margins;
    let usable = (stock.width - m.left - m.right) * (stock.height - m.bottom - m.top);
    let area: f64 = job
        .parts
        .iter()
        .map(|p| {
            f64::from(p.quantity)
                * p.geometry
                    .iter()
                    .map(crate::curves::polygon_area)
                    .sum::<f64>()
        })
        .sum();
    stock.outline.is_empty()
        && stock.defects.is_empty()
        && job
            .parts
            .iter()
            .all(|p| p.geometry.iter().all(|g| g.holes.is_empty()))
        && area <= usable
}

/// The job with only `stock` available.
fn single_stock(job: &Job, stock: &nestbolt_validator::job::Stock) -> Job {
    Job {
        stocks: vec![stock.clone()],
        ..job.clone()
    }
}

/// The one stock size every sheet of `layout` uses, if there is one.
fn used_stock<'j>(job: &'j Job, layout: &Layout) -> Option<&'j nestbolt_validator::job::Stock> {
    let first = &layout.sheets.first()?.stock_id;
    layout
        .sheets
        .iter()
        .all(|s| &s.stock_id == first)
        .then(|| job.stocks.iter().find(|s| &s.id == first))
        .flatten()
}

/// An optional first incumbent. Unsupported stocks/rotations, exhausted stock
/// caps and unsuccessful rectangle trials return to the original constructor.
/// Source geometry and permitted placements remain authoritative.
fn rectangle_warm_start(
    job: &Job,
    seed: u64,
    clock: &Clock,
    budget: f64,
) -> Result<Option<crate::optimize::SearchResult>> {
    if clock.now() >= budget {
        return Ok(None);
    }
    // Keep the ordinary constructor's source-contract preflight before the
    // rectangle packer allocates copies or evaluates orientations.
    let preflight = validate(
        job,
        &Layout {
            version: 1,
            units: job.units,
            sheets: vec![],
            placements: vec![],
        },
    )?;
    ensure!(
        preflight.violations.iter().all(|v| v.code == "quantity"),
        "invalid source job"
    );
    let operations = (budget * RECT_SHARE * RECT_OPERATIONS_PER_SECOND) as u64;
    let packed = crate::rects::pack_until(job, seed, operations, || clock.stopped());
    let Some((layout, used)) = packed else {
        return Ok(None);
    };
    clock.charge(Work::RectOperation, used as f64);
    let validation = validate(job, &layout)?;
    clock.validated(job, &layout);
    if !validation.valid {
        return Ok(None);
    }
    Ok(Some(crate::optimize::SearchResult {
        algorithm: "nestbolt-rectangle-start",
        seed,
        requested_passes: 0,
        completed_passes: 0,
        best: crate::construct::Construction {
            algorithm: "nestbolt-rectangle-start",
            seed,
            collision_checks: 0,
            surrogate_rejections: 0,
            proxy_notes: vec![],
            complete: true,
            unplaced: 0,
            layout,
        },
        validation,
        history: vec![],
        polishing: vec![],
        collision_checks: 0,
        stopped: None,
        fuller: None,
        cut_short: false,
    }))
}

/// When a warm start ends, in clock seconds. A repeatable one is never cut off
/// during its first construction, except by the real-time limit.
#[derive(Clone, Copy)]
struct Until {
    /// Without a first layout. That one then keeps the copies placed so far.
    first: f64,
    /// While parts are missing from its layouts.
    incomplete: f64,
    /// Once a layout holds every part it can.
    complete: f64,
}

/// The repacking warm start: stops at `warm_until` once it has a complete
/// layout, and at `finish` regardless (a repeatable one at `warm_until` once it
/// has any). With [`Fit::Require`], a part that fits no sheet fails it at once
/// with [`crate::construct::Unfit`]. Single-size trials use [`Fit::Grid`]: like
/// before the scan, a size too small for a part is tried and skipped, and a size
/// that a part fits only between quarter turns is skipped too when another size
/// takes it at a quarter turn.
#[allow(clippy::too_many_arguments)]
fn warm_start(
    job: &Job,
    seed: u64,
    clock: &Clock,
    warm_until: f64,
    finish: f64,
    seconds: f64,
    material: Option<&crate::scoring::MaterialAreas>,
    fit: Fit,
) -> Result<crate::optimize::SearchResult> {
    let until = Until {
        first: finish,
        incomplete: match clock.timing() {
            Timing::Wall => finish,
            Timing::Work => warm_until,
        },
        complete: warm_until.min(finish),
    };
    warm_start_reporting(
        job,
        seed,
        clock,
        until,
        seconds,
        material,
        fit,
        &mut |_, _| None,
    )
}

/// [`warm_start`], calling `first` once with its first complete valid layout. A
/// time that `first` returns replaces the one at which complete layouts are enough.
#[allow(clippy::too_many_arguments)]
fn warm_start_reporting(
    job: &Job,
    seed: u64,
    clock: &Clock,
    until: Until,
    seconds: f64,
    material: Option<&crate::scoring::MaterialAreas>,
    fit: Fit,
    first: &mut dyn FnMut(&Layout, &Metrics) -> Option<f64>,
) -> Result<crate::optimize::SearchResult> {
    // Never interrupt the warm start before its first layout, except at the
    // overall deadline (issue #38): a few plain parts take milliseconds, but on a
    // busy computer those can outlast what a short budget leaves.
    let ends = std::cell::Cell::new(until.first);
    let mut until = until;
    let mut reported = false;
    let mut checked = |best: &crate::construct::Construction, check: &Report| {
        let complete = best.complete && check.valid;
        if let (false, true, Some(metrics)) = (reported, complete, &check.metrics) {
            reported = true;
            until.complete = first(&best.layout, metrics).unwrap_or(until.complete);
        }
        ends.set(if complete {
            until.complete
        } else {
            until.incomplete
        });
    };
    let construct = crate::optimize::Options {
        construct: ConstructOptions {
            seed,
            ..ConstructOptions::default()
        },
        passes: 1024,
    };
    let found = match clock.timing() {
        Timing::Wall => {
            let mut probe = || (clock.now() >= ends.get()).then_some(StopReason::Deadline);
            let mut control = Control::new(None, Some(&mut probe)).keep_partial();
            crate::optimize::optimize_controlled_scored(
                job,
                construct,
                &mut control,
                material,
                fit,
                None,
                |_, best, check| checked(best, check),
            )
        }
        Timing::Work => {
            // Charge both incremental constructor checks and independent
            // validations, so few-part curved jobs cannot spin through uncharged
            // validations and large jobs are never restarted or double-charged.
            let vertices = job
                .parts
                .iter()
                .map(|p| proxy_points(p).len())
                .sum::<usize>() as f64
                / job.parts.len().max(1) as f64;
            let weight = (vertices / 16.0).sqrt().max(1.0);
            let started = std::cell::Cell::new(false);
            let charged = std::cell::Cell::new(0_u64);
            let mut probe = |used: u64| {
                let delta = used.saturating_sub(charged.get());
                if delta > 0 {
                    clock.charge(Work::ConstructorCheck, delta as f64 * weight);
                    charged.set(used);
                }
                let now = clock.now();
                if now.is_infinite() {
                    Some(StopReason::Deadline)
                } else if started.get() && now >= ends.get() {
                    Some(StopReason::WorkLimit)
                } else {
                    None
                }
            };
            let mut control = Control::with_used_probe(None, &mut probe).keep_partial();
            let warm = crate::optimize::optimize_controlled_scored(
                job,
                construct,
                &mut control,
                material,
                fit,
                Some(clock),
                |_, best, check| {
                    started.set(true);
                    checked(best, check);
                },
            );
            let remaining = control.collision_checks().saturating_sub(charged.get());
            if remaining > 0 && warm.is_ok() {
                clock.charge(Work::ConstructorCheck, remaining as f64 * weight);
            }
            warm
        }
    };
    found.map_err(|error| match error.downcast_ref::<Interrupted>() {
        Some(Interrupted(StopReason::Cancelled)) | None => error,
        Some(_) => error.context(NoLayout { seconds }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nestbolt_validator::{
        Units,
        job::{Margins, Part, Stock},
    };

    thread_local! {
        /// How often this test prepared the parts of a job for the separator.
        pub(super) static MODELS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    fn job(rotations: Rotations, allow_mirror: bool) -> Job {
        Job {
            version: 1,
            name: "frame test".into(),
            units: Units::Mm,
            clearance: 1.5,
            edge_clearance: 2.5,
            mode: Mode::All,
            parts: vec![Part {
                id: "l".into(),
                quantity: 6,
                geometry: vec![nestbolt_validator::Polygon {
                    outer: vec![
                        [0.0, 0.0],
                        [30.0, 0.0],
                        [30.0, 8.0],
                        [9.0, 8.0],
                        [9.0, 20.0],
                        [0.0, 20.0],
                    ],
                    holes: vec![],
                }],
                rotations,
                allow_mirror,
                priority: 1.0,
            }],
            stocks: vec![Stock {
                id: "sheet".into(),
                width: 70.0,
                height: 50.0,
                count: None,
                margins: Margins {
                    left: 3.0,
                    right: 1.0,
                    bottom: 2.0,
                    top: 4.0,
                },
                outline: vec![],
                defects: vec![],
            }],
        }
    }

    #[test]
    fn strip_frame_round_trips_contract_transforms() {
        for (rotations, mirror) in [
            (Rotations::Free, true),
            (
                Rotations::List {
                    degrees: vec![0.0, 90.0, 180.0, 270.0],
                },
                true,
            ),
            (
                Rotations::List {
                    degrees: vec![0.0, 180.0],
                },
                false,
            ),
            (Rotations::Step { degrees: 45.0 }, true),
        ] {
            let job = job(rotations, mirror);
            let model = Model::new(&job).unwrap();
            let allowed: Vec<f64> = match &job.parts[0].rotations {
                Rotations::Free => vec![0.3, 1.9, 4.0],
                Rotations::List { degrees } => degrees.iter().map(|d| d.to_radians()).collect(),
                Rotations::Step { degrees } => (0..8)
                    .map(|i| (f64::from(i) * degrees).to_radians())
                    .collect(),
            };
            for &angle in &allowed {
                for mirrored in [false, true].into_iter().take(if mirror { 2 } else { 1 }) {
                    let rt = RigidTransform {
                        translation: [21.25, 17.5],
                        rotation_radians: angle,
                        mirrored,
                    };
                    let dt = model.internal(0, &rt);
                    assert!(model.instance.item(0).allowed_orientations().allows(&dt));
                    let back = model.external(0, &dt);
                    assert_eq!(back.mirrored, mirrored);
                    assert!(circular_distance(back.rotation_radians, angle) < 1e-6);
                    for i in 0..2 {
                        assert!((back.translation[i] - rt.translation[i]).abs() < 1e-4);
                    }
                }
            }
        }
    }

    #[test]
    fn quick_start_validates_stock_limits_rotations_and_expired_budgets() {
        let mut job = job(
            Rotations::List {
                degrees: vec![90.0],
            },
            false,
        );
        job.parts[0].quantity = 14;
        let clock = Clock::new(Timing::Work, 30.0);
        let first = rectangle_warm_start(&job, 0, &clock, 1.0).unwrap().unwrap();
        assert!(validate(&job, &first.best.layout).unwrap().valid);
        assert!(
            first
                .best
                .layout
                .placements
                .iter()
                .all(
                    |p| p.transform.rotation_radians == std::f64::consts::FRAC_PI_2
                        && !p.transform.mirrored
                )
        );
        job.stocks[0].count = Some(1);
        assert!(
            rectangle_warm_start(&job, 0, &Clock::new(Timing::Work, 30.0), 1.0)
                .unwrap()
                .is_none()
        );
        job.stocks[0].count = None;
        job.parts[0].rotations = Rotations::List {
            degrees: vec![45.0],
        };
        assert!(
            rectangle_warm_start(&job, 0, &Clock::new(Timing::Work, 30.0), 1.0)
                .unwrap()
                .is_none()
        );
        let expired = Clock::new(Timing::Work, 0.0);
        assert!(
            rectangle_warm_start(&job, 0, &expired, 1.0)
                .unwrap()
                .is_none()
        );
        assert_eq!(expired.counts().rect_operations, 0.0);
        job.version = 2;
        assert!(rectangle_warm_start(&job, 0, &Clock::new(Timing::Work, 30.0), 1.0).is_err());
    }

    #[test]
    fn quick_start_replays_and_falls_back_for_non_quarter_turns() {
        for degrees in [90.0, 45.0] {
            let mut job = job(
                Rotations::List {
                    degrees: vec![degrees],
                },
                false,
            );
            job.parts[0].quantity = 4;
            let options = Options {
                seconds: 1.0,
                quick_start: true,
                timing: Timing::Work,
                time_limit: Some(30.0),
                ..Default::default()
            };
            let a = optimize(&job, options, |_, _| {}).unwrap();
            let b = optimize(&job, options, |_, _| {}).unwrap();
            assert!(a.validation.valid && a.repeatable && b.repeatable);
            assert_eq!(
                serde_json::to_value(&a.layout).unwrap(),
                serde_json::to_value(&b.layout).unwrap()
            );
            assert!(validate(&job, &a.layout).unwrap().valid);
            if degrees == 45.0 {
                let original = optimize(
                    &job,
                    Options {
                        quick_start: false,
                        ..options
                    },
                    |_, _| {},
                )
                .unwrap();
                assert_eq!(
                    serde_json::to_value(&a.layout).unwrap(),
                    serde_json::to_value(&original.layout).unwrap()
                );
            }
        }
    }

    #[test]
    fn partial_first_layout_obeys_the_warm_start_work_limit() {
        let mut job = job(Rotations::List { degrees: vec![0.0] }, false);
        job.stocks[0].count = Some(1);
        job.parts[0].quantity = 20;
        let clock = Clock::new(Timing::Work, 30.0);
        let warm = warm_start(&job, 0, &clock, 0.0, 30.0, 30.0, None, Fit::Require).unwrap();
        assert!(!warm.validation.valid);
        assert_eq!(warm.completed_passes, 1);
        assert!(!clock.hit_hard_limit());
    }

    #[test]
    fn expired_repeatable_warm_start_does_not_retry_without_a_deadline() {
        let job = job(
            Rotations::List {
                degrees: vec![0.0, 90.0],
            },
            false,
        );
        let clock = Clock::new(Timing::Work, 0.0);
        let result = warm_start(&job, 0, &clock, 0.1, 1.0, 1.0, None, Fit::Require);
        assert!(clock.hit_hard_limit());
        let error = result.expect_err("an expired deadline must stop the initial construction");
        assert!(error.to_string().contains("allow more time"), "{error:#}");
    }

    #[test]
    fn deadline_before_first_layout_preserves_the_stop_reason() {
        let job = job(Rotations::Free, false);
        for timing in [Timing::Wall, Timing::Work] {
            let options = Options {
                seconds: 1e-9,
                timing,
                first_layout_seconds: 0.0,
                ..Options::default()
            };
            let error = optimize(&job, options, |_, _| {}).unwrap_err();
            assert_eq!(
                error
                    .downcast_ref::<crate::control::Interrupted>()
                    .map(|e| e.0),
                Some(StopReason::Deadline),
                "{error:#}"
            );
            assert!(error.to_string().contains("allow more time"));
        }
    }

    #[test]
    fn a_short_budget_still_gets_a_first_layout() {
        // The search stops a quarter of a second before its budget ends. Before,
        // that also cut off the first construction, so these searches failed
        // every time, and one or two seconds failed now and then on a busy PC.
        let options = Options {
            seconds: 0.2,
            ..Options::default()
        };
        let mut job = job(Rotations::Free, false);
        for (mode, count, quantity) in [
            (Mode::All, None, 6),
            // Its area fits one sheet: the start that hands over to Sparrow.
            (Mode::All, None, 2),
            (Mode::FillArea, Some(1), 30),
            (Mode::FillArea, Some(2), 30),
        ] {
            job.mode = mode;
            job.stocks[0].count = count;
            job.parts[0].quantity = quantity;
            let result = optimize(&job, options, |_, _| {}).unwrap();
            assert!(validate(&job, &result.layout).unwrap().valid);
            assert!(!result.layout.placements.is_empty(), "{mode:?} {count:?}");
        }
        // A first layout without room for every part says how many it placed,
        // also when their area alone would fit the sheet.
        job.mode = Mode::All;
        job.stocks[0].count = Some(1);
        for quantity in [20, 8] {
            job.parts[0].quantity = quantity;
            let error = optimize(&job, options, |_, _| {}).unwrap_err();
            let incomplete = error.downcast_ref::<Incomplete>().expect("incomplete");
            let placed = incomplete.found.layout.placements.len();
            assert!((1..quantity as usize).contains(&placed));
        }
    }

    #[test]
    fn short_sheet_searches_are_independently_valid() {
        for (rotations, mirror) in [
            (
                Rotations::List {
                    degrees: vec![0.0, 90.0, 180.0, 270.0],
                },
                true,
            ),
            (Rotations::Free, false),
        ] {
            let mut job = job(rotations, mirror);
            job.parts[0].quantity = 14;
            let result = optimize(
                &job,
                Options {
                    seconds: 3.0,
                    // Work budgets finish the warm start on any machine speed.
                    timing: Timing::Work,
                    ..Options::default()
                },
                |_, _| {},
            )
            .unwrap();
            assert!(result.validation.valid);
            assert!(validate(&job, &result.layout).unwrap().valid);
            let warm = result.warm_start.normalized_material;
            assert!(result.validation.metrics.unwrap().normalized_material <= warm);
        }
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(64))]
        #[test]
        fn strip_frame_round_trips_random_jobs(
            width in 20.0..3000.0_f64,
            height in 20.0..3000.0_f64,
            margin in 0.0..0.1_f64,
            clearance in 0.0..2.0_f64,
            edge in 0.0..2.0_f64,
            angles in proptest::collection::vec(0u32..360, 1..6),
            mirror in proptest::prelude::any::<bool>(),
            pick in 0usize..6,
            x in 0.0..1.0_f64,
            y in 0.0..1.0_f64,
        ) {
            let mut job = job(Rotations::List { degrees: angles.iter().map(|&a| f64::from(a)).collect() }, mirror);
            let scale = width.min(height) / 200.0;
            for point in &mut job.parts[0].geometry[0].outer {
                *point = [point[0] * scale, point[1] * scale];
            }
            job.clearance = clearance * scale;
            job.edge_clearance = edge * scale;
            job.stocks[0].width = width;
            job.stocks[0].height = height;
            job.stocks[0].margins = Margins {
                left: margin * width,
                right: margin * width / 2.0,
                bottom: margin * height,
                top: margin * height / 3.0,
            };
            let model = Model::new(&job).unwrap();
            let angle = f64::from(angles[pick % angles.len()]).to_radians();
            for mirrored in [false, true].into_iter().take(if mirror { 2 } else { 1 }) {
                let rt = RigidTransform {
                    translation: [x * width, y * height],
                    rotation_radians: angle,
                    mirrored,
                };
                let dt = model.internal(0, &rt);
                proptest::prop_assert!(model.instance.item(0).allowed_orientations().allows(&dt));
                let back = model.external(0, &dt);
                proptest::prop_assert_eq!(back.mirrored, mirrored);
                proptest::prop_assert!(circular_distance(back.rotation_radians, angle) < 1e-6);
                for i in 0..2 {
                    proptest::prop_assert!((back.translation[i] - rt.translation[i]).abs() < 1e-6 * width.max(height));
                }
            }
        }
    }

    #[test]
    fn defects_stay_clear_in_sheet_search() {
        let mut job = job(
            Rotations::List {
                degrees: vec![0.0, 90.0, 180.0, 270.0],
            },
            false,
        );
        job.parts[0].quantity = 10;
        job.edge_clearance = job.clearance;
        job.stocks[0].defects = vec![nestbolt_validator::Polygon {
            outer: vec![[30.0, 18.0], [42.0, 18.0], [42.0, 30.0], [30.0, 30.0]],
            holes: vec![],
        }];
        let result = optimize(
            &job,
            Options {
                seconds: 4.0,
                // Work budgets finish the warm start on any machine speed.
                timing: Timing::Work,
                ..Options::default()
            },
            |_, _| {},
        )
        .unwrap();
        assert!(result.unsupported.is_none());
        assert!(validate(&job, &result.layout).unwrap().valid);
        // A larger edge clearance cannot be kept around defects yet.
        job.edge_clearance = job.clearance + 0.5;
        assert!(Model::new(&job).is_err());
    }

    #[test]
    fn several_stock_sizes_search_one_size() {
        let mut job = job(Rotations::Free, false);
        job.parts[0].quantity = 10;
        // A small capped offcut that cannot hold every part, then the sheet.
        job.stocks.insert(
            0,
            Stock {
                id: "offcut".into(),
                width: 40.0,
                height: 30.0,
                count: Some(1),
                ..job.stocks[0].clone()
            },
        );
        let mut shown = 0;
        let result = optimize(
            &job,
            Options {
                seconds: 6.0,
                // Work budgets finish the warm start on any machine speed.
                timing: Timing::Work,
                ..Options::default()
            },
            |_, layout| {
                if let Some(layout) = layout() {
                    assert!(validate(&job, &layout).unwrap().valid);
                    shown += 1;
                }
            },
        )
        .unwrap();
        assert!(result.unsupported.is_none(), "{:?}", result.unsupported);
        assert!(validate(&job, &result.layout).unwrap().valid);
        assert!(result.validation.valid);
        let metrics = result.validation.metrics.unwrap();
        assert!(metrics.normalized_material <= result.warm_start.normalized_material);
        // Progress material is the whole job's, as in the final report.
        assert!((result.history[0].material - result.warm_start.normalized_material).abs() < 1e-12);
        assert!(shown >= 1, "the warm start is offered to live previews");
    }

    #[test]
    fn sparrow_takes_one_sheet_of_hole_free_parts() {
        let mut job = job(
            Rotations::List {
                degrees: vec![0.0, 90.0, 180.0, 270.0],
            },
            false,
        );
        job.parts[0].quantity = 3;
        assert!(sparrow_shaped(&job));
        let result = optimize(
            &job,
            Options {
                seconds: 4.0,
                ..Options::default()
            },
            |_, _| {},
        )
        .unwrap();
        assert!(validate(&job, &result.layout).unwrap().valid);
        assert_eq!(result.validation.metrics.as_ref().unwrap().sheets_used, 1);
        assert!(
            result.history.iter().any(|p| p.stage == "sparrow"),
            "{:?}",
            result.history
        );
        // Holes, defects or several sheets' worth of parts keep our own search.
        let mut holed = job.clone();
        holed.parts[0].geometry[0].holes =
            vec![vec![[2.0, 2.0], [2.0, 5.0], [5.0, 5.0], [5.0, 2.0]]];
        assert!(!sparrow_shaped(&holed));
        let mut many = job.clone();
        many.parts[0].quantity = 40;
        assert!(!sparrow_shaped(&many));
    }

    #[test]
    // Stopped mid-search on a strip that can never fit, unmodified Sparrow trips
    // its own debug assertion on a NaN loss; release builds have no such check and
    // our search resumes from the last validated layout. check.py runs it in release.
    #[cfg_attr(debug_assertions, ignore = "upstream Sparrow debug assertion")]
    fn sparrow_hands_back_when_its_strip_cannot_fit_the_sheet() {
        // Two fixed 40 x 22 plates pass the area test (1,760 of 2,904 mm2 usable)
        // but with 1 mm spacing cannot share one 66 x 44 sheet, so Sparrow
        // never fits and our search finishes the job on two sheets.
        let mut job = job(Rotations::List { degrees: vec![0.0] }, false);
        job.clearance = 1.0;
        job.edge_clearance = 1.0;
        job.parts[0].quantity = 2;
        job.parts[0].geometry[0].outer = vec![[0.0, 0.0], [40.0, 0.0], [40.0, 22.0], [0.0, 22.0]];
        assert!(sparrow_shaped(&job));
        let result = optimize(
            &job,
            Options {
                seconds: 4.0,
                ..Options::default()
            },
            |_, _| {},
        )
        .unwrap();
        assert!(validate(&job, &result.layout).unwrap().valid);
        assert_eq!(result.validation.metrics.as_ref().unwrap().sheets_used, 2);
        assert!(result.elapsed_seconds < 4.5, "{}", result.elapsed_seconds);
    }

    #[test]
    fn remnant_outline_keeps_the_general_search() {
        let mut job = job(Rotations::Free, false);
        job.stocks[0].outline = vec![nestbolt_validator::Polygon {
            outer: vec![
                [0.0, 0.0],
                [70.0, 0.0],
                [70.0, 25.0],
                [35.0, 25.0],
                [35.0, 50.0],
                [0.0, 50.0],
            ],
            holes: vec![],
        }];
        job.parts[0].quantity = 3;
        let result = optimize(
            &job,
            Options {
                seconds: 6.0,
                timing: Timing::Work,
                ..Options::default()
            },
            |_, _| {},
        )
        .unwrap();
        assert!(result.unsupported.is_some());
        assert!(result.validation.valid);
    }

    fn free_rectangle(id: &str, width: f64, height: f64) -> Part {
        Part {
            id: id.into(),
            quantity: 1,
            geometry: vec![nestbolt_validator::job::rectangle(0.0, 0.0, width, height)],
            rotations: Rotations::Free,
            allow_mirror: false,
            priority: 1.0,
        }
    }

    #[test]
    fn a_free_part_that_fits_only_between_quarter_turns_nests() {
        // Issue #36: a 1020 x 10 strip on a 1000 x 300 sheet without margins
        // fits about 12.5 to 16.4 degrees off a quarter turn, never at one.
        for mirror in [false, true] {
            let mut job = job(Rotations::Free, false);
            job.parts = vec![free_rectangle("strip", 1020.0, 10.0)];
            job.parts[0].allow_mirror = mirror;
            job.stocks[0].width = 1000.0;
            job.stocks[0].height = 300.0;
            job.stocks[0].margins = Margins::default();
            job.clearance = 1.0;
            job.edge_clearance = 0.0;
            let result = optimize(
                &job,
                Options {
                    seconds: 2.0,
                    seed: 1,
                    timing: Timing::Work,
                    // Real time, for a computer busy with other programs.
                    time_limit: Some(60.0),
                    ..Options::default()
                },
                |_, _| {},
            )
            .unwrap();
            assert!(validate(&job, &result.layout).unwrap().valid);
            assert_eq!(result.layout.placements.len(), 1);
        }
    }

    #[test]
    fn the_first_look_is_a_valid_layout_before_the_holes_are_filled() {
        let mut job = job(Rotations::Free, false);
        let mut frame = free_rectangle("frame", 40.0, 30.0);
        frame.geometry[0]
            .holes
            .push(nestbolt_validator::job::rectangle(5.0, 5.0, 30.0, 20.0).outer);
        job.parts.push(frame);
        let stages = |timing| {
            let mut stages = vec![];
            optimize(
                &job,
                Options {
                    seconds: 2.0,
                    timing,
                    first_look: true,
                    ..Options::default()
                },
                |p, layout| {
                    let layout = layout().unwrap();
                    assert!(validate(&job, &layout).unwrap().valid);
                    stages.push(p.stage);
                },
            )
            .unwrap();
            assert_eq!(stages[1..].iter().filter(|s| **s == "look").count(), 0);
            stages[0]
        };
        // Its share of two seconds can pass without one while other programs take the processor.
        assert!((0..5).any(|_| stages(Timing::Wall) == "look"));
        assert_eq!(stages(Timing::Work), FIRST);
    }

    #[test]
    fn the_first_complete_layout_is_reported_when_it_is_found() {
        // Before, nothing was reported until the warm start's tenth of the budget
        // had passed, and nothing at all in the fill modes with several designs.
        let mut job = job(Rotations::Free, false);
        let mut frame = free_rectangle("frame", 40.0, 30.0);
        frame.quantity = 3;
        frame.geometry[0]
            .holes
            .push(nestbolt_validator::job::rectangle(5.0, 5.0, 30.0, 20.0).outer);
        job.parts.push(frame);
        for (mode, count) in [(Mode::All, None), (Mode::FillArea, Some(1))] {
            job.mode = mode;
            job.stocks[0].count = count;
            let mut seen = vec![];
            let result = optimize(
                &job,
                Options {
                    seconds: 4.0,
                    timing: Timing::Work,
                    time_limit: Some(120.0),
                    ..Options::default()
                },
                |p, layout| {
                    let layout = layout().unwrap();
                    assert!(validate(&job, &layout).unwrap().valid);
                    if mode == Mode::All {
                        assert_eq!(layout.placements.len(), 9);
                    }
                    seen.push(*p);
                },
            )
            .unwrap();
            assert_eq!(seen[0].stage, FIRST, "{mode:?}");
            assert_eq!(seen.iter().filter(|p| p.stage == FIRST).count(), 1);
            // The history starts with the finished warm start, as before.
            assert_ne!(result.history[0].stage, FIRST);
            let warm = &result.history[0];
            assert!(
                seen[0].elapsed_seconds < warm.elapsed_seconds * 0.75,
                "{mode:?}: first at {} s, warm start at {} s",
                seen[0].elapsed_seconds,
                warm.elapsed_seconds
            );
        }
    }

    #[test]
    fn a_first_layout_does_not_wait_for_the_separator() {
        // Preparing detailed parts for it can take longer than all the time there is.
        // These six parts fit one sheet, so on the wall clock Sparrow comes next.
        let job = job(Rotations::Free, false);
        for timing in [Timing::Work, Timing::Wall] {
            MODELS.set(0);
            let mut seen = vec![];
            let stop = Stop::default();
            let options = Options {
                seconds: 60.0,
                timing,
                stop: Some(&stop),
                ..Options::default()
            };
            let result = optimize(&job, options, |p, _| {
                seen.push((p.stage, MODELS.get()));
                if p.stage != FIRST {
                    stop.stop();
                }
            });
            assert!(result.unwrap().validation.valid);
            assert_eq!(seen[0], (FIRST, 0), "{timing:?}: {seen:?}");
            assert_eq!(seen[1], ("warm", 1), "{timing:?}: {seen:?}");
        }
    }

    #[test]
    fn a_first_layout_no_better_than_the_look_is_not_reported() {
        // Parts too large for the frame's hole: grouping changes nothing, so the
        // search's first construction is the look's own layout again.
        let mut job = job(Rotations::Free, false);
        let mut frame = free_rectangle("frame", 40.0, 30.0);
        frame.geometry[0]
            .holes
            .push(nestbolt_validator::job::rectangle(15.0, 10.0, 10.0, 10.0).outer);
        job.parts.push(frame);
        let mut seen = vec![];
        optimize(
            &job,
            Options {
                seconds: 2.0,
                first_look: true,
                ..Options::default()
            },
            |p, _| seen.push(*p),
        )
        .unwrap();
        // A stalled computer can use up the look's fifth of a second; then the first layout is news.
        if seen[0].stage == "look" {
            assert!(seen.iter().all(|p| p.stage != FIRST), "{seen:?}");
        }
    }

    #[test]
    fn a_fill_with_nothing_placed_reports_no_first_layout() {
        let mut job = job(Rotations::Free, false);
        job.mode = Mode::FillArea;
        job.parts = vec![
            free_rectangle("wide", 90.0, 60.0),
            free_rectangle("tall", 95.0, 60.0),
        ];
        let mut stages = vec![];
        let result = optimize(
            &job,
            Options {
                seconds: 1.0,
                timing: Timing::Work,
                time_limit: Some(60.0),
                ..Options::default()
            },
            |p, _| stages.push(p.stage),
        )
        .unwrap();
        assert!(result.layout.placements.is_empty());
        assert!(!stages.contains(&FIRST), "{stages:?}");
    }

    #[test]
    fn a_part_that_fits_no_sheet_fails_at_once_naming_it() {
        // The usable 66 x 44 area's diagonal is 79 mm. Before, the wall-clock
        // warm start kept repacking the other parts for its whole budget and
        // then asked for more time.
        let mut plain = job(Rotations::Free, false);
        plain.parts.push(free_rectangle("strip", 90.0, 4.0));
        // A holed part filled with smaller ones is named by its own id, not by
        // its group's.
        let mut frame = free_rectangle("frame", 90.0, 40.0);
        frame.geometry[0]
            .holes
            .push(nestbolt_validator::job::rectangle(10.0, 5.0, 50.0, 30.0).outer);
        let mut filled = job(Rotations::Free, false);
        filled.parts.push(frame);
        let clock = Clock::new(Timing::Wall, 30.0);
        assert!(
            crate::holes::group(&filled, &clock, 6.0, 0)
                .unwrap()
                .riders_placed
                > 0
        );
        for (job, name) in [(plain, "strip"), (filled, "frame")] {
            let started = std::time::Instant::now();
            let error = optimize(
                &job,
                Options {
                    seconds: 30.0,
                    ..Options::default()
                },
                |_, _| {},
            )
            .expect_err(name);
            let message = format!("{error:#}");
            assert!(
                message.starts_with(&format!(
                    "part {name} does not fit any sheet at its allowed rotations"
                )),
                "{message}"
            );
            assert!(started.elapsed().as_secs_f64() < 10.0, "{message}");
        }
    }

    #[test]
    fn a_part_that_fits_no_sheet_fails_before_the_first_construction() {
        let mut job = job(Rotations::Free, false);
        job.parts.push(free_rectangle("strip", 90.0, 4.0));
        let options = crate::optimize::Options {
            construct: ConstructOptions::default(),
            passes: 1,
        };
        for fit in [Fit::Require, Fit::Scan] {
            let mut control = Control::unlimited();
            let result = crate::optimize::optimize_controlled_scored(
                &job,
                options,
                &mut control,
                None,
                fit,
                None,
                |_, _, _| {},
            );
            if fit == Fit::Require {
                let error = result.unwrap_err();
                assert_eq!(
                    error
                        .downcast_ref::<crate::construct::Unfit>()
                        .unwrap()
                        .part,
                    "strip"
                );
                assert_eq!(control.collision_checks(), 0);
            } else {
                assert!(!result.unwrap().best.complete);
                assert!(control.collision_checks() > 0);
            }
        }
    }

    #[test]
    fn single_size_warm_starts_keep_the_grid() {
        // The strip fits the 1100 x 100 size at a quarter turn and the 1000 x
        // 300 size only between quarter turns. As before the scan, the
        // single-size warm starts use the grid, so the strip stays on an
        // 1100 x 100 sheet, which cannot hold the square as well. Scanning the
        // 1000 x 300 size's warm start put both on one sheet of it, changing
        // the repeatable result of a job whose parts all fit at a grid angle.
        let mut job = job(Rotations::Free, false);
        job.parts = vec![
            free_rectangle("strip", 1020.0, 10.0),
            free_rectangle("square", 100.0, 100.0),
        ];
        job.clearance = 1.0;
        job.edge_clearance = 0.0;
        let sheet = job.stocks[0].clone();
        job.stocks = [("long", 1100.0, 100.0), ("wide", 1000.0, 300.0)]
            .map(|(id, width, height)| Stock {
                id: id.into(),
                width,
                height,
                margins: Margins::default(),
                ..sheet.clone()
            })
            .into();
        let result = optimize(
            &job,
            Options {
                seconds: 3.0,
                seed: 1,
                timing: Timing::Work,
                time_limit: Some(60.0),
                ..Options::default()
            },
            |_, _| {},
        )
        .unwrap();
        assert!(validate(&job, &result.layout).unwrap().valid);
        assert_eq!(result.layout.sheets.len(), 2);
    }

    #[test]
    fn repeatable_part_in_hole_warm_start_respects_budget_and_repeats() {
        // Issue #38: when riders fill a holed frame, the grouped job has one
        // complex part. Warm-start validations must charge the work clock so a
        // short repeatable budget finishes cleanly and replays identically.
        let mut frame = Part {
            id: "frame".into(),
            quantity: 1,
            geometry: vec![nestbolt_validator::Polygon {
                outer: vec![[0.0, 0.0], [300.0, 0.0], [300.0, 200.0], [0.0, 200.0]],
                holes: vec![vec![
                    [30.0, 30.0],
                    [270.0, 30.0],
                    [270.0, 170.0],
                    [30.0, 170.0],
                ]],
            }],
            rotations: Rotations::List {
                degrees: vec![0.0, 180.0],
            },
            allow_mirror: false,
            priority: 1.0,
        };
        // Add a second small hole so validation does meaningful Clipper2 work.
        frame.geometry[0]
            .holes
            .push(vec![[8.0, 8.0], [20.0, 8.0], [20.0, 20.0], [8.0, 20.0]]);
        let washer = Part {
            id: "washer".into(),
            quantity: 4,
            geometry: vec![nestbolt_validator::job::rectangle(0.0, 0.0, 50.0, 50.0)],
            rotations: Rotations::List {
                degrees: vec![0.0, 180.0],
            },
            allow_mirror: false,
            priority: 1.0,
        };
        let mut j = job(
            Rotations::List {
                degrees: vec![0.0, 180.0],
            },
            false,
        );
        j.parts = vec![frame, washer];
        j.stocks[0].width = 320.0;
        j.stocks[0].height = 220.0;
        j.clearance = 1.0;
        j.edge_clearance = 0.5;
        let run = || {
            optimize(
                &j,
                Options {
                    seconds: 2.0,
                    seed: 1,
                    timing: Timing::Work,
                    time_limit: Some(10.0),
                    ..Options::default()
                },
                |_, _| {},
            )
            .unwrap()
        };
        let a = run();
        let b = run();
        assert!(
            a.repeatable,
            "expected repeatable run, elapsed={}",
            a.elapsed_seconds
        );
        assert!(a.riders > 0);
        assert!(a.counts.validated_vertices > 0.0);
        assert_eq!(
            serde_json::to_string(&a.layout).unwrap(),
            serde_json::to_string(&b.layout).unwrap()
        );
    }
}
