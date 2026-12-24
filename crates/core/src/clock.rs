//! Search time. Wall mode measures real seconds for equal-budget benchmarks.
//! Work mode converts deterministic work counts to seconds with fixed,
//! versioned coefficients, so the same job, seed and budget give the same
//! layout; the real budget remains a hard limit, and hitting it is reported as
//! an incomplete, non-repeatable outcome.
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use jagua_rs::Instant;
use serde::Serialize;

use crate::control::Stop;

pub const WORK_VERSION: &str = "nestbolt-work-v6";

/// Kinds of deterministic work, with reference seconds per unit (AMD Ryzen 9
/// 7950X3D, one core). Changing a coefficient changes repeatable results.
#[derive(Clone, Copy, Debug)]
pub enum Work {
    /// One sample evaluation (collision query and loss).
    Evaluation,
    /// One vertex of an evaluated shape.
    EvaluatedVertex,
    /// One item in a collision-tracker rebuild.
    TrackedItem,
    /// One item re-registered by a container swap or snapshot rebuild.
    RegisteredItem,
    /// One container (with its static hazards) built.
    Container,
    /// One constructor collision check.
    ConstructorCheck,
    /// One vertex of a shape in a collision-tracker rebuild.
    TrackedVertex,
    /// One placed vertex checked by the independent validator.
    ValidatedVertex,
    /// One free-rectangle visit in bounding-rectangle packing.
    RectOperation,
}

// v1 was fitted on 16 development jobs (20 s wall-clock runs, jagua-rs 1.1.0):
// predicted/real time 0.72-1.23 per job. v2 adds rectangle packing, measured
// at 2.0e8-2.7e8 operations per second on the small box jobs. v4 separates
// warm-start validation charging (`ValidatedVertex`) from constructor collision
// checks (`ConstructorCheck`: 5.0e-7 s/check, 2.0e6 checks/s) and eliminates
// warm-start double-charging on large jobs (issue #38).
//
// v5 refits the six collision-engine kinds for jagua-rs 2.0.0, whose flat
// hazard index answers the same queries in less time: 58 development jobs with
// separator work, 20 s wall-clock runs, least squared log error with a pull
// towards one common factor. Predicted/real time is 0.46-1.96 per job (median
// 0.95); the v4 values gave 0.87-4.61 (median 1.65) on this engine. Constructor
// checks, validation and rectangle packing keep their v4 values.
//
// v6 keeps the v5 values; the jobs `sheets::fill_count::eligible` accepts take
// the count search unless they carry the common-line search bonus, so those
// repeatable layouts differ from v5.
const COEFFICIENTS: [f64; 9] = [
    1.2e-6,
    7.6e-9,
    1.2e-5,
    1.2e-6,
    0.037,
    1.0 / crate::sheets::CHECKS_PER_SECOND,
    8.7e-7,
    4.0e-6,
    5.0e-9,
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Timing {
    Wall,
    Work,
}

struct Inner {
    start: Instant,
    timing: Timing,
    counts: Cell<[f64; 9]>,
    /// Real-time limit, in seconds since start.
    hard: f64,
    hit_hard: Cell<bool>,
    stop: Option<Stop>,
}

/// Raw work counts behind the clock, for calibration and reports.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Counts {
    pub evaluations: f64,
    pub evaluated_vertices: f64,
    pub tracked_items: f64,
    pub registered_items: f64,
    pub containers: f64,
    pub constructor_checks: f64,
    pub tracked_vertices: f64,
    pub validated_vertices: f64,
    pub rect_operations: f64,
}

#[derive(Clone)]
pub struct Clock(Rc<Inner>);

impl Clock {
    pub fn new(timing: Timing, hard_limit_seconds: f64) -> Self {
        Self::stoppable(timing, hard_limit_seconds, None)
    }

    /// A clock that `stop` ends: from then on it is past every deadline.
    pub fn stoppable(timing: Timing, hard_limit_seconds: f64, stop: Option<&Stop>) -> Self {
        Self(Rc::new(Inner {
            start: Instant::now(),
            timing,
            counts: Cell::new([0.0; 9]),
            hard: hard_limit_seconds,
            hit_hard: Cell::new(false),
            stop: stop.cloned(),
        }))
    }

    pub fn timing(&self) -> Timing {
        self.0.timing
    }

    pub fn real(&self) -> f64 {
        self.0.start.elapsed().as_secs_f64()
    }

    /// Reference seconds of the work charged so far.
    pub fn work(&self) -> f64 {
        self.0
            .counts
            .get()
            .iter()
            .zip(COEFFICIENTS)
            .map(|(n, c)| n * c)
            .sum()
    }

    /// Seconds since start: real, or charged work in reference seconds. Infinite
    /// once the search is stopped or a repeatable one reaches its real-time limit,
    /// so that every deadline has passed. [`elapsed`](Self::elapsed) stays finite.
    pub fn now(&self) -> f64 {
        if self.stopped() {
            self.0.hit_hard.set(true);
            return f64::INFINITY;
        }
        match self.0.timing {
            Timing::Wall => self.real(),
            Timing::Work => {
                if self.real() >= self.0.hard {
                    self.0.hit_hard.set(true);
                    f64::INFINITY
                } else {
                    self.work()
                }
            }
        }
    }

    /// [`now`](Self::now) for a report: the time that was used, also after the end.
    pub fn elapsed(&self) -> f64 {
        let now = self.now();
        match self.0.timing {
            _ if now.is_finite() => now,
            Timing::Wall => self.real(),
            Timing::Work => self.work(),
        }
    }

    /// True once the search was told to stop.
    pub fn stopped(&self) -> bool {
        self.0.stop.as_ref().is_some_and(Stop::is_stopped)
    }

    /// Record deterministic work.
    pub fn charge(&self, kind: Work, amount: f64) {
        let mut c = self.0.counts.get();
        c[kind as usize] += amount;
        self.0.counts.set(c);
    }

    pub fn counts(&self) -> Counts {
        let c = self.0.counts.get();
        Counts {
            evaluations: c[0],
            evaluated_vertices: c[1],
            tracked_items: c[2],
            registered_items: c[3],
            containers: c[4],
            constructor_checks: c[5],
            tracked_vertices: c[6],
            validated_vertices: c[7],
            rect_operations: c[8],
        }
    }

    /// Charge one independent check of `layout` against `job`.
    pub fn validated(
        &self,
        job: &nestbolt_validator::job::Job,
        layout: &nestbolt_validator::job::Layout,
    ) {
        let vertices: std::collections::HashMap<&str, usize> = job
            .parts
            .iter()
            .map(|p| {
                let n = p
                    .geometry
                    .iter()
                    .map(|g| g.outer.len() + g.holes.iter().map(Vec::len).sum::<usize>())
                    .sum();
                (p.id.as_str(), n)
            })
            .collect();
        let total: usize = layout
            .placements
            .iter()
            .map(|p| vertices.get(p.part_id.as_str()).copied().unwrap_or(0))
            .sum();
        self.charge(Work::ValidatedVertex, total as f64);
    }

    /// True once work mode ended at the real-time limit, or the search was stopped:
    /// the work done then depends on this run.
    pub fn hit_hard_limit(&self) -> bool {
        self.0.hit_hard.get()
    }

    /// A real instant for APIs that need one, `at` clock seconds from start.
    /// Exact in wall mode; in work mode the hard limit.
    pub fn instant(&self, at: f64) -> Instant {
        match self.0.timing {
            Timing::Wall => self.0.start + Duration::from_secs_f64(at.max(0.0)),
            Timing::Work => self.0.start + Duration::from_secs_f64(self.0.hard),
        }
    }
}

/// Stops search when the clock reaches `at`.
#[derive(Clone)]
pub struct Deadline {
    pub clock: Clock,
    pub at: f64,
}

impl Deadline {
    pub fn passed(&self) -> bool {
        let now = self.clock.now();
        // A share of the time left after the end is not a number, and has passed too.
        now >= self.at || now.is_infinite()
    }
}

impl sparrow::util::terminator::Terminator for Deadline {
    fn kill(&self) -> bool {
        self.passed()
    }
    fn new_timeout(&mut self, duration: Duration) {
        self.at = self.at.min(self.clock.now() + duration.as_secs_f64());
    }
    fn timeout_at(&self) -> Option<Instant> {
        Some(self.clock.instant(self.at))
    }
}
