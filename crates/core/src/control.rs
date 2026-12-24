//! Cooperative interruption shared by native and browser search. A collision
//! quota is deterministic; an external cancellation/deadline is not a work quota.
use std::{
    error::Error,
    fmt,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use serde::Serialize;

/// Ends a running search from outside it: Ctrl+C, or a client that cancels.
/// Clones share one switch, and it stays on. The search ends at its next
/// checkpoint, well within a second for ordinary jobs, with the best complete
/// layout it has, or with [`StopReason::Cancelled`] when it has none.
#[derive(Clone, Debug, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    WorkLimit,
    Cancelled,
    Deadline,
}

#[derive(Debug)]
pub struct Interrupted(pub StopReason);

impl fmt::Display for Interrupted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            StopReason::Cancelled => write!(f, "stopped before every part had a place"),
            reason => write!(f, "search interrupted: {reason:?}"),
        }
    }
}
impl Error for Interrupted {}

/// Whether a search failed only because its [`Stop`] was raised before it had a
/// complete layout: nothing is wrong with the job, and there is nothing to save.
pub fn was_stopped(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<Interrupted>()
        .is_some_and(|e| e.0 == StopReason::Cancelled)
}

enum Probe<'a> {
    Plain(&'a mut dyn FnMut() -> Option<StopReason>),
    WithUsed(&'a mut dyn FnMut(u64) -> Option<StopReason>),
}

pub struct Control<'a> {
    limit: Option<u64>,
    used: u64,
    probe: Option<Probe<'a>>,
    stopped: Option<StopReason>,
    keeps_partial: bool,
}

impl<'a> Control<'a> {
    pub fn new(
        limit: Option<u64>,
        probe: Option<&'a mut dyn FnMut() -> Option<StopReason>>,
    ) -> Self {
        Self {
            limit,
            used: 0,
            probe: probe.map(Probe::Plain),
            stopped: None,
            keeps_partial: false,
        }
    }

    pub(crate) fn with_used_probe(
        limit: Option<u64>,
        probe: &'a mut dyn FnMut(u64) -> Option<StopReason>,
    ) -> Self {
        Self {
            limit,
            used: 0,
            probe: Some(Probe::WithUsed(probe)),
            stopped: None,
            keeps_partial: false,
        }
    }

    /// Interrupted during its first construction, the search then keeps the
    /// copies placed so far, if any, instead of failing.
    pub(crate) fn keep_partial(mut self) -> Self {
        self.keeps_partial = true;
        self
    }

    pub(crate) fn keeps_partial(&self) -> bool {
        self.keeps_partial
    }

    pub fn unlimited() -> Self {
        Self::new(None, None)
    }

    pub fn collision_checks(&self) -> u64 {
        self.used
    }

    pub fn stop_reason(&self) -> Option<StopReason> {
        self.stopped
    }

    /// Check between geometry imports, parts and passes. Individual upstream
    /// geometry calls and independent validation are not preempted midway.
    pub(crate) fn checkpoint(&mut self) -> Result<(), Interrupted> {
        if self.stopped.is_none() {
            let used = self.used;
            self.stopped = self.probe.as_mut().and_then(|probe| match probe {
                Probe::Plain(f) => f(),
                Probe::WithUsed(f) => f(used),
            });
        }
        self.stopped
            .map_or(Ok(()), |reason| Err(Interrupted(reason)))
    }

    pub(crate) fn before_collision(&mut self) -> Result<(), Interrupted> {
        if self.used.is_multiple_of(64) || self.stopped.is_some() {
            self.checkpoint()?;
        }
        if self.limit.is_some_and(|limit| self.used >= limit) {
            self.stopped = Some(StopReason::WorkLimit);
            return Err(Interrupted(StopReason::WorkLimit));
        }
        self.used += 1;
        Ok(())
    }
}
