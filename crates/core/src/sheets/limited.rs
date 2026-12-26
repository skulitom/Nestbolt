//! A limited number of sheets. The first layout often needs a sheet or two more
//! than the search does, so the limit is held against the result of the search
//! and not against its start.

use super::*;

/// [`optimize_job`], with the limit of a single rectangular stock size left out
/// of the search where the first layout may exceed it by a little.
pub(super) fn optimize(
    job: &Job,
    options: Options,
    clock: &Clock,
    budget: f64,
    material: Option<&crate::scoring::MaterialAreas>,
    held: Option<&HashMap<String, usize>>,
    mut progress: impl FnMut(&Progress, &dyn Fn() -> Option<Layout>),
) -> Result<SheetResult> {
    let count = match job.stocks.as_slice() {
        [stock] if job.mode == Mode::All && could_fit(job) => stock.count,
        _ => None,
    };
    let Some(count) = count.map(|c| c as usize) else {
        return optimize_job(job, options, clock, budget, material, held, progress);
    };
    let mut open = job.clone();
    open.stocks[0].count = None;
    let shown = |p: &Progress, layout: &dyn Fn() -> Option<Layout>| {
        if p.sheets <= count {
            progress(p, layout);
        }
    };
    let mut result = optimize_job(&open, options, clock, budget, material, held, shown)?;
    if result.layout.sheets.len() > count {
        // What the fullest sheets hold.
        let mut sheets = std::collections::BTreeMap::<&str, Vec<String>>::new();
        for p in &result.layout.placements {
            let parts = sheets.entry(&p.sheet_id).or_default();
            parts.push(p.part_id.clone());
        }
        let mut sheets: Vec<_> = sheets.into_values().collect();
        let copies = |parts: &Vec<String>| -> usize {
            held.map_or(parts.len(), |held| parts.iter().map(|id| held[id]).sum())
        };
        sheets.sort_by_key(|parts| std::cmp::Reverse(copies(parts)));
        return Err(Incomplete {
            seconds: options.seconds,
            placed: sheets.into_iter().take(count).flatten().collect(),
        }
        .into());
    }
    result.history.retain(|p| p.sheets <= count);
    result.validation = validate(job, &result.layout)?;
    clock.validated(job, &result.layout);
    ensure!(result.validation.valid, "the limited layout is not valid");
    Ok(result)
}

/// Whether the parts' area leaves any hope for the limit, and the search can
/// take the job. The shapes are not imported to find out: the first layout
/// would wait for it, and its own construction imports the same outlines.
fn could_fit(job: &Job) -> bool {
    let stock = &job.stocks[0];
    let m = stock.margins;
    let usable = (stock.width - m.left - m.right) * (stock.height - m.bottom - m.top);
    let parts: f64 = (job.parts.iter())
        .map(|p| {
            let one: f64 = p.geometry.iter().map(crate::curves::polygon_area).sum();
            f64::from(p.quantity) * one
        })
        .sum();
    (stock.count).is_some_and(|c| c > 0 && f64::from(c) * usable >= parts)
        && Model::check(job).is_ok()
}
