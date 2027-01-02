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

use std::collections::HashMap;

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
use crate::control::{Control, StopReason};
use crate::optimize::Fit;

mod fill_count;
mod limited;
mod native;
mod repeat;
mod vstrip;

#[derive(Clone, Copy, Debug)]
pub struct Options {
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
}

impl Default for Options {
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
        }
    }
}

/// The budget ended before every part had a place.
#[derive(Debug)]
pub struct Incomplete {
    pub seconds: f64,
    /// The part id of each copy in the best layout found.
    pub placed: Vec<String>,
}

impl std::fmt::Display for Incomplete {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "could not place every part in {} s: allow more time, more sheets or fewer parts",
            self.seconds
        )
    }
}

impl std::error::Error for Incomplete {}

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

#[cfg(test)]
thread_local! {
    /// How often this thread imported a job's shapes for the separation.
    static IMPORTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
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
    /// What the separation cannot take, told without importing the shapes.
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
        let (height, full, separation, _) = Self::strip(job);
        ensure!(
            height > separation && full > separation,
            "sheet margins and clearances leave no usable area"
        );
        for part in &job.parts {
            if let Rotations::Step { degrees } = part.rotations {
                ensure!(
                    (360.0 / degrees).ceil() <= 65536.0,
                    "rotation step exceeds 65,536 angles"
                );
            }
        }
        Ok(())
    }

    /// The strip's height and full width, the engine's separation, and how far
    /// the strip reaches past the usable sheet.
    fn strip(job: &Job) -> (f64, f64, f64, f64) {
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
        let height = stock.width - m.left - m.right + 2.0 * expand;
        let full = stock.height - m.bottom - m.top + 2.0 * expand;
        (height, full, separation, expand)
    }

    fn new(job: &'a Job) -> Result<Self> {
        Self::check(job)?;
        #[cfg(test)]
        IMPORTS.set(IMPORTS.get() + 1);
        let stock = &job.stocks[0];
        let m = stock.margins;
        let (height, full, separation, expand) = Self::strip(job);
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

/// What a search reports while it runs: its figures, and the layout on request.
pub(crate) type ProgressCallback<'a> = dyn FnMut(&Progress, &dyn Fn() -> Option<Layout>) + 'a;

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
        let elapsed = self.clock.now();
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
///
/// On a fit failure, downcast the error to [`crate::construct::Unfit`] for
/// the part id. Format with `{error:#}` for the part and sheet dimensions.
pub fn optimize(
    job: &Job,
    options: Options,
    progress: impl FnMut(&Progress, &dyn Fn() -> Option<Layout>),
) -> Result<SheetResult> {
    optimize_with_part_in_hole(job, options, true, progress)
        .map_err(|error| crate::explain::sheet_failure(job, error))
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

/// Offer a checked preview before grouping parts inside holes. Neither
/// constructor supplies a seed to the search, which still runs on the groups.
fn first_look(
    job: &Job,
    options: Options,
    clock: &Clock,
    until: f64,
    progress: &mut impl FnMut(&Progress, &dyn Fn() -> Option<Layout>),
) -> Option<f64> {
    // Prepare the fallback while there is time. With detailed curves a single
    // constructor step can run past the allowance before its next clock check.
    let backup = rectangle_warm_start(job, options.seed, clock, until, 0.0)
        .ok()
        .flatten();
    let look = if (options.quick_start && backup.is_some()) || clock.now() >= until {
        backup
    } else {
        warm_start(
            job,
            options.seed,
            clock,
            0.0,
            until,
            options.seconds,
            Fit::Require,
        )
        .ok()
        .filter(|start| start.best.complete && start.validation.valid)
        .or(backup)
    }?;
    let metrics = look.validation.metrics.as_ref()?;
    let shown = Progress {
        elapsed_seconds: clock.now(),
        stage: "look",
        sheets: metrics.sheets_used,
        material: metrics.normalized_material,
    };
    progress(&shown, &|| Some(look.best.layout.clone()));
    Some(shown.material)
}

/// The stage of a warm start's first complete layout, reported when it is found
/// rather than when the warm start ends, usually a tenth of the budget later. The
/// search has already checked it and charged for that, so results do not change.
pub(crate) const FIRST: &str = "first";
/// The stages of layouts shown before the first search result.
pub const QUICK_STAGES: [&str; 2] = ["look", FIRST];
/// The stage after the search: the leads of the layout found are checked.
pub const LEADS_STAGE: &str = "leads";

fn report_first(
    clock: &Clock,
    layout: &Layout,
    metrics: &Metrics,
    progress: &mut impl FnMut(&Progress, &dyn Fn() -> Option<Layout>),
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

fn optimize_with_areas_switched(
    job: &Job,
    options: Options,
    allow_part_in_hole: bool,
    material: Option<&crate::scoring::MaterialAreas>,
    bonus: Option<&crate::common_line::search::Bonus<'_>>,
    fill_count: bool,
    mut progress: impl FnMut(&Progress, &dyn Fn() -> Option<Layout>),
) -> Result<SheetResult> {
    search_sheets(
        job,
        options,
        allow_part_in_hole,
        material,
        bonus,
        fill_count,
        &mut progress,
    )
}

/// The search behind every entry point. It takes one type of callback: were it generic too,
/// each closure passed in, as dozens of tests do, would compile the whole search again.
fn search_sheets(
    job: &Job,
    options: Options,
    allow_part_in_hole: bool,
    material: Option<&crate::scoring::MaterialAreas>,
    bonus: Option<&crate::common_line::search::Bonus<'_>>,
    fill_count: bool,
    mut progress: &mut ProgressCallback<'_>,
) -> Result<SheetResult> {
    ensure!(
        options.seconds > 0.0 && options.seconds <= 300.0,
        "sheet budget must be in (0, 300] seconds"
    );
    ensure!(options.window >= 1, "the window needs at least one sheet");
    let limit = match options.timing {
        Timing::Work => options.time_limit.unwrap_or(options.seconds),
        Timing::Wall => options.seconds,
    };
    ensure!(
        limit >= options.seconds && limit <= 3600.0,
        "the time limit must be between the budget and 3600 seconds"
    );
    let started = Instant::now();
    let clock = Clock::new(options.timing, limit);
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
    let debug = std::env::var_os("NESTBOLT_DEBUG").is_some();
    if debug {
        eprintln!(
            "debug phase group: real {:.2} clock {:.2}",
            clock.real(),
            clock.now()
        );
    }
    // Improved layouts are offered to the caller lazily, with riders expanded,
    // so callers that only log progress pay nothing.
    let live = |p: &Progress, layout: &dyn Fn() -> Option<Layout>| {
        // After a first look, only a better first layout is news.
        if p.stage == FIRST && look.is_some_and(|shown| p.material >= shown) {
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
    let mut result = if fill_count && bonus.is_none() && fill_count::eligible(&grouped.job) {
        fill_count::optimize(
            &grouped.job,
            options,
            &clock,
            search_budget,
            fill_material,
            live,
        )
    } else {
        limited::optimize(
            &grouped.job,
            options,
            &clock,
            search_budget,
            fill_material,
            grouped.copies_held().as_ref(),
            live,
        )
    }
    .map_err(|mut error| {
        if let Some(incomplete) = error.downcast_mut::<Incomplete>() {
            incomplete.placed = grouped.original_ids(job, &incomplete.placed);
        }
        // A filled host that fits no sheet is named by its own id.
        if let Some(unfit) = error.downcast_mut::<crate::construct::Unfit>()
            && let Some(id) = grouped.host_id(job, &unfit.part)
        {
            unfit.part = id.to_owned();
        }
        error
    })?;
    if debug {
        eprintln!(
            "debug phase search: real {:.2} clock {:.2}",
            clock.real(),
            clock.now()
        );
    }
    let mut grouped_layout = None;
    if grouped.riders_placed > 0 {
        let expanded = grouped.expand(job, &result.layout)?;
        let validation = validate(job, &expanded)?;
        ensure!(
            validation.valid,
            "expanded part-in-part layout failed independent validation: {:?}",
            validation.violations
        );
        let previous = std::mem::replace(&mut result.layout, expanded);
        if bonus.is_some() {
            grouped_layout = Some(previous);
        }
        result.validation = validation;
    }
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
    result.riders = grouped.riders_placed;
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

/// For a single copy the bounding box is an exact fit test on empty rectangular
/// stock. The rectangle packer's first pass considers every permitted quarter
/// turn and puts the lowest fitting box at the bottom margin. A mirror cannot
/// improve its height. Other angles may give a better offcut, even if a quarter
/// turn fits, so leave those to the ordinary search.
fn single_quarter_turn_part(job: &Job) -> bool {
    let ([part], [stock]) = (job.parts.as_slice(), job.stocks.as_slice()) else {
        return false;
    };
    job.mode == Mode::All
        && part.quantity == 1
        && stock.outline.is_empty()
        && stock.defects.is_empty()
        && match &part.rotations {
            Rotations::Free => false,
            Rotations::Step { degrees } => degrees % 90.0 == 0.0,
            Rotations::List { degrees } => degrees.iter().all(|d| d % 90.0 == 0.0),
        }
}

fn optimize_job(
    job: &Job,
    options: Options,
    clock: &Clock,
    budget: f64,
    material: Option<&crate::scoring::MaterialAreas>,
    held: Option<&HashMap<String, usize>>,
    mut progress: impl FnMut(&Progress, &dyn Fn() -> Option<Layout>),
) -> Result<SheetResult> {
    let finish = match clock.timing() {
        Timing::Wall => budget - 0.25,
        Timing::Work => budget,
    };
    // Importing detailed shapes can consume the entire first-layout budget.
    // Both constructors can report a checked layout before asking for the model.
    let model = std::cell::OnceCell::new();
    let imported = || {
        model.get_or_init(|| {
            let from = clock.real();
            let model = Model::new(job);
            if std::env::var_os("NESTBOLT_DEBUG").is_some() {
                eprintln!(
                    "debug phase model: real {:.2} clock {:.2} took {:.2}",
                    clock.real(),
                    clock.now(),
                    clock.real() - from
                );
            }
            model
        })
    };
    // Several stock sizes or remnant outlines: the separator then works on the
    // one rectangular size the warm start used, a sub-job whose layouts stay
    // valid for the whole job.
    let restrictable = std::cell::LazyCell::new(|| {
        imported().is_err()
            && job.stocks.len() > 1
            && job
                .stocks
                .iter()
                .any(|s| Model::new(&single_stock(job, s)).is_ok())
    });
    // For a hole-free job whose area fits one rectangular stock without defects,
    // keep the first complete repacking as a fallback and give Sparrow the rest
    // of the budget. Ask only after the first construction, like `restrictable`.
    let single = std::cell::LazyCell::new(|| clock.timing() == Timing::Wall && sparrow_shaped(job));
    let delegate = std::cell::LazyCell::new(|| *single && imported().is_ok());
    let warm_until = || {
        if *delegate {
            0.0
        } else if imported().is_ok() || *restrictable {
            budget * options.warm_fraction
        } else {
            finish
        }
    };
    // A part that fits no sheet fails at once, rather than after the warm start.
    let fit = if job.mode == Mode::All {
        Fit::Require
    } else {
        Fit::Scan
    };
    let first_by = finish.max(options.first_layout_seconds);
    let operations = (budget * RECT_SHARE * RECT_OPERATIONS_PER_SECOND) as u64;
    // A single wall-clock attempt to save a sheet by staggering L sections
    // or pairing opposing tapers. Keep a checked fallback throughout.
    let try_long = |sheets: usize| -> Result<Option<(Layout, Report)>> {
        if sheets < 2 || clock.timing() != Timing::Wall || clock.now() >= finish {
            return Ok(None);
        }
        let until = finish.min(clock.now() + budget * RECT_SHARE);
        let Some(layout) =
            crate::rects::pack_long(job, options.seed, sheets - 1, operations, || {
                clock.now() >= until
            })
        else {
            return Ok(None);
        };
        let report = validate(job, &layout)?;
        clock.validated(job, &layout);
        Ok(report.valid.then_some((layout, report)))
    };
    let mut early = Ok(None);
    // At most one copy to place and no obstacles: skip both expensive geometry
    // imports if the placement passes the original check, including any lead
    // allowances. Keep work-mode schedules and grouped jobs unchanged.
    let direct = clock.timing() == Timing::Wall && held.is_none() && single_quarter_turn_part(job);
    let rectangle_first = options.quick_start || direct;
    let rectangle = || {
        rectangle_warm_start(
            job,
            options.seed,
            clock,
            budget,
            options.first_layout_seconds,
        )
    };
    let first = if rectangle_first { rectangle()? } else { None };
    let (mut warm, rectangle_started) = if let Some(start) = first {
        (start, true)
    } else {
        match warm_start_reporting(
            job,
            options.seed,
            clock,
            &warm_until,
            finish,
            first_by,
            options.seconds,
            material,
            held,
            fit,
            &mut |layout, metrics| {
                // Asking for Sparrow's model can use the rest of a short
                // budget. Try the single-sheet candidate before importing it.
                // Under a stock limit this can be the first usable preview.
                if *single {
                    early = try_long(layout.sheets.len());
                    if let Ok(Some((fewer, report))) = &early {
                        let metrics = report.metrics.as_ref().expect("valid long-part layout");
                        return report_first(clock, fewer, metrics, &mut progress);
                    }
                }
                report_first(clock, layout, metrics, &mut progress);
            },
        ) {
            Ok(start) => (start, false),
            // The collision guard can consume the last fraction of a millimetre
            // at a stock edge. Before naming a part as unfit, try the original
            // bounding boxes once. Only a complete, independently checked
            // layout can replace that error.
            Err(error) if !rectangle_first && error.is::<crate::construct::Unfit>() => {
                (rectangle()?.ok_or(error)?, true)
            }
            Err(error) => return Err(error),
        }
    };
    if rectangle_started {
        let metrics = warm
            .validation
            .metrics
            .as_ref()
            .expect("valid rectangle start");
        report_first(clock, &warm.best.layout, metrics, &mut progress);
        if direct {
            let result = finish_warm(warm, options, clock, None);
            progress(&result.history[0], &|| Some(result.layout.clone()));
            return Ok(result);
        }
    }
    if !(warm.best.complete && warm.validation.valid) {
        let placed = warm.best.layout.placements;
        return Err(Incomplete {
            seconds: options.seconds,
            placed: placed.into_iter().map(|p| p.part_id).collect(),
        }
        .into());
    }
    let delegated = !rectangle_started && *delegate;
    // Packed bounding rectangles suit near-rectangular parts; keep them if better.
    if let Some((layout, used)) = (!delegated && !rectangle_started)
        .then(|| crate::rects::pack(job, options.seed, operations))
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
    let long = if rectangle_started || !*single {
        try_long(warm.best.layout.sheets.len())?
    } else {
        early?
    };
    if let Some((layout, report)) = long
        && layout.sheets.len() < warm.best.layout.sheets.len()
    {
        warm.best.layout = layout;
        warm.validation = report;
    }
    if std::env::var_os("NESTBOLT_DEBUG").is_some() {
        eprintln!(
            "debug phase warm: real {:.2} clock {:.2}",
            clock.real(),
            clock.now()
        );
    }
    let restricted: Option<Job>;
    // The full job's own warm start, when a single-size start replaced it.
    let mut fallback: Option<(Layout, Report)> = None;
    let restrictable = *restrictable;
    let model = match model.into_inner().expect("`restrictable` asked for it") {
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
                            fit,
                        )?;
                        if more.best.complete
                            && more.validation.valid
                            && better(
                                more.validation.metrics.as_ref().expect("valid layout"),
                                warm.validation.metrics.as_ref().expect("valid warm start"),
                            )
                        {
                            warm = more;
                        }
                    }
                    return Ok(finish_warm(warm, options, clock, Some(reason.to_string())));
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
    let elapsed = clock.now();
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
    if let Some(mut sheets) = sheets {
        if sheets.len() > options.window
            && let Some(layout) = repeat::start(model.job, sheets.len(), options, clock, finish)?
            && search.accept_layout(layout, "repeat")?
        {
            sheets = model.sheets_of(&search.best.0)?;
        }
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
        elapsed_seconds: clock.now(),
        work: 0.0,
        counts: Default::default(),
        repeatable: false,
    })
}

/// A checked construction that needs no separator or cannot use it.
fn finish_warm(
    warm: crate::optimize::SearchResult,
    options: Options,
    clock: &Clock,
    unsupported: Option<String>,
) -> SheetResult {
    let metrics = warm.validation.metrics.clone().expect("valid warm start");
    let elapsed = clock.now();
    SheetResult {
        algorithm: "nestbolt-sheet-separator-v1",
        seed: options.seed,
        seconds: options.seconds,
        riders: 0,
        history: vec![Progress {
            elapsed_seconds: elapsed,
            stage: if unsupported.is_some() {
                "general"
            } else {
                "warm"
            },
            sheets: metrics.sheets_used,
            material: metrics.normalized_material,
        }],
        unsupported,
        warm_start: metrics,
        layout: warm.best.layout,
        validation: warm.validation,
        stats: Stats::default(),
        accepted_at_seconds: elapsed,
        elapsed_seconds: elapsed,
        work: 0.0,
        counts: Default::default(),
        repeatable: false,
    }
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
    let parts = parts_area(job);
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
        if Model::new(&sub).is_err() || now >= finish {
            continue;
        }
        let Ok(start) = warm_start(
            &sub,
            options.seed,
            clock,
            now + share,
            (now + 2.0 * share).min(finish),
            options.seconds,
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
    stock.outline.is_empty()
        && stock.defects.is_empty()
        && job
            .parts
            .iter()
            .all(|p| p.geometry.iter().all(|g| g.holes.is_empty()))
        && parts_area(job) <= usable
}

/// Net area of all copies of a job's parts.
fn parts_area(job: &Job) -> f64 {
    job.parts
        .iter()
        .map(|p| f64::from(p.quantity) * part_area(p))
        .sum()
}

/// Net area of one copy.
pub(crate) fn part_area(part: &nestbolt_validator::job::Part) -> f64 {
    part.geometry.iter().map(crate::curves::polygon_area).sum()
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
    first_layout_seconds: f64,
) -> Result<Option<crate::optimize::SearchResult>> {
    // Importing the collision shapes may already have used a short wall
    // budget when the fit check fails. Honour the same first-layout allowance
    // as the constructor, without increasing the rectangle operation budget.
    let deadline = match clock.timing() {
        Timing::Wall => budget.max(first_layout_seconds),
        Timing::Work => budget,
    };
    if clock.now() >= deadline {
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
    // A single box needs at most four orientation visits and a split into
    // two rectangles (2² comparisons). Shuffling it cannot improve the fit.
    let operations = if clock.timing() == Timing::Wall && single_quarter_turn_part(job) {
        operations.min(4 + 2 * 2)
    } else {
        operations
    };
    let Some((layout, used)) = crate::rects::pack(job, seed, operations) else {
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
    }))
}

/// The repacking warm start: stops at `warm_until` once it has a complete
/// layout, and at `finish` regardless. With [`Fit::Require`], a part that fits
/// no sheet fails it at once with [`crate::construct::Unfit`]. Single-size
/// trials use [`Fit::Grid`]: like before the scan, a size too small for a part
/// is tried and skipped, and a size that a part fits only between quarter
/// turns is skipped too when another size takes it at a quarter turn.
fn warm_start(
    job: &Job,
    seed: u64,
    clock: &Clock,
    warm_until: f64,
    finish: f64,
    seconds: f64,
    fit: Fit,
) -> Result<crate::optimize::SearchResult> {
    warm_start_reporting(
        job,
        seed,
        clock,
        &|| warm_until,
        finish,
        finish,
        seconds,
        None,
        None,
        fit,
        &mut |_, _| {},
    )
}

/// [`warm_start`], calling `first` once with its first complete valid layout. On
/// the clock, the first construction may run until `first_by`, not only `finish`.
/// `warm_until` is asked for only once the first construction is finished.
#[allow(clippy::too_many_arguments)]
fn warm_start_reporting(
    job: &Job,
    seed: u64,
    clock: &Clock,
    warm_until: &dyn Fn() -> f64,
    finish: f64,
    first_by: f64,
    seconds: f64,
    material: Option<&crate::scoring::MaterialAreas>,
    held: Option<&HashMap<String, usize>>,
    fit: Fit,
    first: &mut dyn FnMut(&Layout, &Metrics),
) -> Result<crate::optimize::SearchResult> {
    let mut reported = false;
    let mut first = |best: &crate::construct::Construction, check: &Report| {
        if let (false, true, true, Some(metrics)) =
            (reported, best.complete, check.valid, &check.metrics)
        {
            reported = true;
            first(&best.layout, metrics);
        }
    };
    let explain_interruption = |e: anyhow::Error| {
        if e.is::<crate::control::Interrupted>() {
            // The time the first construction really had.
            let allowed = match clock.timing() {
                Timing::Wall => seconds.max(first_by),
                Timing::Work => seconds,
            };
            let allowed = if allowed < 0.01 {
                allowed
            } else {
                (allowed * 100.0).round() / 100.0
            };
            e.context(format!(
                "no complete layout within {allowed} s: these parts are many or detailed; allow more time"
            ))
        } else {
            e
        }
    };
    let construct = crate::optimize::Options {
        construct: ConstructOptions {
            seed,
            ..ConstructOptions::default()
        },
        passes: 1024,
    };
    Ok(match clock.timing() {
        Timing::Wall => {
            // Never interrupt the warm start before its first complete layout,
            // except at the overall deadline, nor the first construction before
            // `first_by`: a few plain parts take milliseconds, but on a busy
            // computer those can outlast what a short budget leaves.
            let constructed = std::cell::Cell::new(false);
            let complete = std::cell::Cell::new(false);
            let mut probe = || {
                let now = clock.now();
                let deadline = if constructed.get() { finish } else { first_by };
                (now >= deadline || (complete.get() && now >= warm_until()))
                    .then_some(StopReason::Deadline)
            };
            let mut control = Control::new(None, Some(&mut probe));
            crate::optimize::optimize_controlled_scored(
                job,
                construct,
                &mut control,
                material,
                held,
                fit,
                None,
                |p, best, check| {
                    constructed.set(true);
                    if p.complete && (p.accepted || p.pass > 0) {
                        complete.set(true);
                    }
                    first(best, check);
                },
            )
            .map_err(explain_interruption)?
        }
        Timing::Work => {
            // Never interrupt pass 0 for the warm-start work budget (only the
            // real hard limit can stop it); once a first layout exists, charge
            // both incremental constructor checks and independent validations
            // against `warm_until` so few-part curved jobs cannot spin through
            // uncharged validations and large jobs are never restarted or
            // double-charged (issue #38).
            let vertices = job
                .parts
                .iter()
                .map(|p| proxy_points(p).len())
                .sum::<usize>() as f64
                / job.parts.len().max(1) as f64;
            let weight = (vertices / 16.0).sqrt().max(1.0);
            let initial_finished = std::cell::Cell::new(false);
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
                } else if initial_finished.get() && now >= warm_until() {
                    Some(StopReason::WorkLimit)
                } else {
                    None
                }
            };
            let mut control = Control::with_used_probe(None, &mut probe);
            let warm = crate::optimize::optimize_controlled_scored(
                job,
                construct,
                &mut control,
                material,
                held,
                fit,
                Some(clock),
                |_, best, check| {
                    initial_finished.set(true);
                    first(best, check);
                },
            )
            .map_err(explain_interruption)?;
            let remaining = control.collision_checks().saturating_sub(charged.get());
            if remaining > 0 {
                clock.charge(Work::ConstructorCheck, remaining as f64 * weight);
            }
            warm
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nestbolt_validator::{
        Units,
        job::{Margins, Part, Stock},
    };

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
        let first = rectangle_warm_start(&job, 0, &clock, 1.0, 0.0)
            .unwrap()
            .unwrap();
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
            rectangle_warm_start(&job, 0, &Clock::new(Timing::Work, 30.0), 1.0, 0.0)
                .unwrap()
                .is_none()
        );
        job.stocks[0].count = None;
        job.parts[0].rotations = Rotations::List {
            degrees: vec![45.0],
        };
        assert!(
            rectangle_warm_start(&job, 0, &Clock::new(Timing::Work, 30.0), 1.0, 0.0)
                .unwrap()
                .is_none()
        );
        let expired = Clock::new(Timing::Work, 0.0);
        assert!(
            rectangle_warm_start(&job, 0, &expired, 1.0, 5.0)
                .unwrap()
                .is_none()
        );
        assert_eq!(expired.counts().rect_operations, 0.0);
        job.version = 2;
        assert!(rectangle_warm_start(&job, 0, &Clock::new(Timing::Work, 30.0), 1.0, 0.0).is_err());
    }

    #[test]
    fn single_quarter_turn_part_finishes_without_importing_the_separator() {
        let mut job = job(
            Rotations::List {
                degrees: vec![90.0, 180.0],
            },
            true,
        );
        job.parts[0].quantity = 1;
        job.stocks[0].count = Some(1);
        // Both rotations fit the wide stock. Only the taller one fits the narrow stock.
        for (width, angle, height) in [(70.0, 180.0, 20.0), (32.0, 90.0, 30.0)] {
            job.stocks[0].width = width;
            IMPORTS.set(0);
            let mut stages = Vec::new();
            let result = optimize(&job, Options::default(), |event, layout| {
                assert!(validate(&job, &layout().unwrap()).unwrap().valid);
                stages.push(event.stage);
            })
            .unwrap();
            assert_eq!(IMPORTS.get(), 0);
            assert_eq!(stages, [FIRST, "warm"]);
            assert_eq!(result.history.len(), 1);
            assert!(!result.repeatable);
            let placed = &result.layout.placements[0];
            assert_eq!(placed.transform.rotation_radians.to_degrees(), angle);
            let used = result.validation.metrics.unwrap().last_sheet_used_height;
            // Margins of 2 and 4, and 2.5 clearance at each edge.
            assert!((used - height - 11.0).abs() < 0.001);
        }
    }

    #[test]
    fn single_quarter_turn_part_keeps_other_searches_and_the_work_schedule() {
        let mut job = job(Rotations::Step { degrees: 90.0 }, false);
        assert!(!single_quarter_turn_part(&job));
        job.parts[0].quantity = 1;
        assert!(single_quarter_turn_part(&job));
        IMPORTS.set(0);
        let result = optimize(
            &job,
            Options {
                seconds: 0.5,
                timing: Timing::Work,
                time_limit: Some(60.0),
                ..Options::default()
            },
            |_, _| {},
        )
        .unwrap();
        assert!(result.repeatable && result.validation.valid);
        assert!(IMPORTS.get() > 0);
        job.mode = Mode::FillArea;
        assert!(!single_quarter_turn_part(&job));
        job.mode = Mode::All;
        job.stocks[0]
            .defects
            .push(nestbolt_validator::job::rectangle(4.0, 4.0, 2.0, 2.0));
        assert!(!single_quarter_turn_part(&job));
        job.stocks[0].defects.clear();
        for angles in [
            Rotations::Free,
            Rotations::Step { degrees: 15.0 },
            Rotations::List {
                degrees: vec![0.0, 37.5],
            },
        ] {
            job.parts[0].rotations = angles;
            assert!(!single_quarter_turn_part(&job));
        }
    }

    #[test]
    fn quick_start_reports_a_complete_layout_before_importing_the_search_model() {
        let mut job = job(Rotations::Free, false);
        job.parts[0].quantity = 4;
        assert!(sparrow_shaped(&job));
        for timing in [Timing::Wall, Timing::Work] {
            IMPORTS.set(0);
            let mut stages = Vec::new();
            let options = Options {
                seconds: 1.0,
                quick_start: true,
                timing,
                time_limit: Some(30.0),
                ..Options::default()
            };
            let result = optimize(&job, options, |event, layout| {
                if stages.is_empty() {
                    assert_eq!(event.stage, FIRST, "{timing:?}");
                    assert_eq!(IMPORTS.get(), 0, "{timing:?}");
                    let layout = layout().expect("the operator can use the first layout");
                    assert_eq!(layout.placements.len(), 4);
                    assert!(validate(&job, &layout).unwrap().valid);
                }
                stages.push(event.stage);
            })
            .unwrap();
            assert_eq!(stages.iter().filter(|&&stage| stage == FIRST).count(), 1);
            assert!(IMPORTS.get() > 0, "still runs the search, {timing:?}");
            assert!(result.validation.valid);
        }
    }

    #[test]
    fn facing_pairs_can_meet_a_stock_limit_that_the_first_layout_exceeds() {
        let mut job: Job =
            serde_json::from_str(include_str!("../../../examples/taper-job.json")).unwrap();
        job.stocks[0].count = Some(3);
        let options = Options {
            seconds: 3.0,
            seed: 0,
            quick_start: true,
            timing: Timing::Wall,
            ..Options::default()
        };
        let mut shown = Vec::new();
        let result = optimize(&job, options, |event, layout| {
            shown.push(event.sheets);
            assert!(validate(&job, &layout().unwrap()).unwrap().valid);
        })
        .unwrap();
        assert!(shown.contains(&3));
        assert!(shown.iter().all(|&n| n <= 3));
        assert_eq!(result.layout.placements.len(), 7);
        assert_eq!(result.layout.sheets.len(), 3);
        assert!(validate(&job, &result.layout).unwrap().valid);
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
        let warm = warm_start(&job, 0, &clock, 0.0, 30.0, 30.0, Fit::Require).unwrap();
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
        let result = warm_start(&job, 0, &clock, 0.1, 1.0, 1.0, Fit::Require);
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
            assert!((1..quantity as usize).contains(&incomplete.placed.len()));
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
    fn hole_free_angles_keep_the_checked_layout_with_one_sheet_available() {
        let mut job: Job =
            serde_json::from_str(include_str!("../../../examples/angle-job.json")).unwrap();
        job.stocks[0].count = Some(1);
        assert!(sparrow_shaped(&job));
        IMPORTS.set(0);
        let mut first = None;
        let result = optimize(
            &job,
            Options {
                seconds: 5.0,
                ..Options::default()
            },
            |p, snapshot| {
                assert_eq!(p.sheets, 1);
                if first.is_none() {
                    first = Some((p.stage, IMPORTS.get()));
                    assert!(validate(&job, &snapshot().unwrap()).unwrap().valid);
                }
            },
        )
        .unwrap();
        assert_eq!(first, Some((FIRST, 0)));
        assert_eq!(result.warm_start.sheets_used, 1);
        assert_eq!(result.layout.placements.len(), 30);
        assert!(validate(&job, &result.layout).unwrap().valid);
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

    // 1480 mm inside the margins. A 1479.95 mm panel leaves 0.025 mm
    // per side when centred, more than the requested 0.005 mm but less
    // than the constructor's conservative collision guard. The other
    // dimension rules out turning the panel lengthwise.
    fn wide_panel() -> Job {
        serde_json::from_str(include_str!("../../../examples/edge-fit-job.json")).unwrap()
    }

    #[test]
    fn wide_panel_is_checked_against_the_requested_edge_clearance() {
        for timing in [Timing::Work, Timing::Wall] {
            let options = Options {
                seconds: 0.1,
                timing,
                time_limit: Some(30.0),
                ..Options::default()
            };
            for copies in [1, 2] {
                let mut job = wide_panel();
                job.parts.truncate(copies);
                let mut first = 0;
                let result = optimize(&job, options, |event, layout| {
                    assert!(validate(&job, &layout().unwrap()).unwrap().valid);
                    if event.stage == FIRST {
                        first += 1;
                    }
                })
                .unwrap();
                assert_eq!(first, 1);
                assert_eq!(result.layout.placements.len(), copies);
                assert_eq!(result.layout.sheets.len(), 1);
                assert!(validate(&job, &result.layout).unwrap().valid);
                if timing == Timing::Work {
                    assert!(result.repeatable && result.counts.rect_operations > 0.0);
                }
            }
        }
    }

    #[test]
    fn a_rejected_panel_reports_the_size_in_the_jobs_own_units() {
        for (units, unit) in [
            (Units::Mm, " mm"),
            (Units::Inch, " in"),
            (Units::Unitless, ""),
        ] {
            let mut job = wide_panel();
            job.units = units;
            job.parts[0].geometry = free_rectangle("panel", 1479.991, 1720.0).geometry;
            let err =
                optimize(&job, Options::default(), |_, _| panic!("invalid preview")).unwrap_err();
            let message = format!("{err:#}");
            let unfit = err.downcast::<crate::construct::Unfit>().unwrap();
            assert_eq!(unfit.part, "panel");
            assert!(message.starts_with(&unfit.to_string()), "{message}");
            for detail in [
                format!("panel is 1479.991 × 1720.0{unit};"),
                format!("0.005{unit} reserved at each edge"),
                format!("1479.99 × 2979.99{unit} remain"),
            ] {
                assert!(message.contains(&detail), "{message}");
            }
        }
    }

    #[test]
    fn wide_panel_still_respects_the_stock_edges_and_rotation_rule() {
        let mut turned = wide_panel();
        turned.parts[0].rotations = Rotations::List {
            degrees: vec![90.0],
        };
        // 0.001 mm wider than the margin and edge allowances permit.
        let mut too_wide = wide_panel();
        too_wide.parts[0].geometry = free_rectangle("panel", 1479.991, 1720.0).geometry;
        for job in [too_wide, turned] {
            let err =
                optimize(&job, Options::default(), |_, _| panic!("invalid preview")).unwrap_err();
            assert_eq!(
                err.downcast_ref::<crate::construct::Unfit>().unwrap().part,
                "panel"
            );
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
    fn the_preview_before_grouping_respects_quick_start_and_unsupported_angles() {
        let mut job = job(Rotations::Free, false);
        let mut frame = free_rectangle("frame", 40.0, 30.0);
        frame.geometry[0]
            .holes
            .push(nestbolt_validator::job::rectangle(5.0, 5.0, 30.0, 20.0).outer);
        job.parts.push(frame);
        let options = Options {
            quick_start: true,
            first_look: true,
            ..Options::default()
        };
        for angle in [0.0, 45.0] {
            job.parts[0].rotations = Rotations::List {
                degrees: vec![angle],
            };
            let clock = Clock::new(Timing::Wall, 30.0);
            let mut seen = 0;
            let material = first_look(&job, options, &clock, 5.0, &mut |event, layout| {
                assert_eq!(event.stage, "look");
                let layout = layout().unwrap();
                assert_eq!(layout.placements.len(), 7);
                assert!(validate(&job, &layout).unwrap().valid);
                seen += 1;
            });
            assert!(material.is_some());
            assert_eq!(seen, 1);
            assert_eq!(clock.counts().rect_operations > 0.0, angle == 0.0);
        }
    }

    #[test]
    fn a_tight_frame_can_have_a_checked_preview_when_the_first_construction_misses() {
        let mut job = job(Rotations::Free, false);
        // There is 61 by 39 mm inside the required margins and edge gap.
        // The ordinary constructor reserves extra space for its collision model.
        let mut frame = free_rectangle("frame", 60.999, 38.999);
        frame.geometry[0]
            .holes
            .push(nestbolt_validator::job::rectangle(10.0, 10.0, 10.0, 10.0).outer);
        job.parts = vec![frame];
        job.stocks[0].count = Some(1);
        let preview = |job: &Job| {
            let clock = Clock::new(Timing::Wall, 30.0);
            first_look(job, Options::default(), &clock, 5.0, &mut |_, layout| {
                assert!(validate(job, &layout().unwrap()).unwrap().valid);
            })
        };
        assert!(preview(&job).is_some());
        job.stocks[0].width -= 1.0;
        assert!(preview(&job).is_none());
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
    fn the_first_layout_does_not_wait_for_the_separation_model() {
        let single = job(Rotations::Free, false);
        assert!(sparrow_shaped(&single));
        let mut open = job(Rotations::Free, false);
        open.parts[0].quantity = 14;
        let mut limited = open.clone();
        limited.stocks[0].count = Some(14);
        let mut two_sizes = open.clone();
        two_sizes.stocks.push(Stock {
            id: "wide".into(),
            width: 90.0,
            ..open.stocks[0].clone()
        });
        for (name, job) in [
            ("single sheet candidate", single),
            ("open", open),
            ("limited", limited),
            ("two sizes", two_sizes),
        ] {
            for timing in [Timing::Work, Timing::Wall] {
                IMPORTS.set(0);
                let mut before_first = None;
                let options = Options {
                    seconds: 1.5,
                    timing,
                    time_limit: Some(120.0),
                    ..Options::default()
                };
                optimize(&job, options, |p, _| {
                    before_first.get_or_insert((p.stage, IMPORTS.get()));
                })
                .unwrap();
                assert_eq!(before_first, Some((FIRST, 0)), "{name}, {timing:?}");
                assert!(IMPORTS.get() > 0, "{name}, {timing:?}: no model at all");
            }
        }
    }

    #[test]
    fn a_first_layout_no_better_than_the_look_is_not_reported() {
        // The parts cannot fit the hole. Use the same rectangle constructor
        // twice so the two layouts tie even on a busy runner. With the default
        // search only the preview can fall back to rectangles and the first
        // layout can genuinely use less material.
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
                quick_start: true,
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
            assert!(message.contains(&format!("{name} is 90.0 ×")), "{message}");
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
