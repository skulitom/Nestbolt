//! Large orders. The window search improves only the last sheets of a layout, so
//! an order for many copies on many sheets would keep most of its first layout.
//! Its parts repeat, though: a smaller order with the same mix is searched well,
//! and its sheets are cut several times over.

use super::*;

/// Sheets of the smaller order. A few are searched well in a short time; more of
/// them, up to a window, are taken when the parts have too few copies for that.
const SIZE: usize = 4;
/// The share of the remaining time for it.
const SHARE: f64 = 0.5;
/// The share of the order's area that has to repeat.
const REPEATED: f64 = 0.8;

/// A smaller order, searched: how often to cut each of its sheets but the
/// emptiest one, whose parts go to the rest of the order.
struct Batch {
    times: u32,
    kept: Vec<Vec<Placement>>,
}

/// Area of all copies of a job's parts.
fn area(job: &Job) -> f64 {
    let part = |p: &nestbolt_validator::job::Part| f64::from(p.quantity) * area_of(p);
    job.parts.iter().map(part).sum()
}

fn area_of(part: &nestbolt_validator::job::Part) -> f64 {
    part.geometry.iter().map(crate::curves::polygon_area).sum()
}

/// Search a fraction of an order that fills a few sheets, repeat those sheets, and
/// construct what is left over. The result covers the whole job but has not been
/// checked. `None` when too few parts repeat, or time runs out.
pub(super) fn start(
    job: &Job,
    sheets: usize,
    options: Options,
    clock: &Clock,
    finish: f64,
) -> Result<Option<Layout>> {
    let enough = area(job) * REPEATED;
    let Some((part, times)) = (SIZE..=options.window.max(SIZE))
        .filter_map(|size| u32::try_from(sheets.div_ceil(size)).ok())
        .filter(|&times| times > 1)
        .map(|times| (share_of(job, times), times))
        .find(|(part, times)| area(part) * f64::from(*times) >= enough)
    else {
        return Ok(None);
    };
    let now = clock.now();
    let until = now + (finish - now) * SHARE;
    let Some(kept) = search(&part, options, clock, until)? else {
        return Ok(None);
    };
    let batch = Batch { times, kept };
    let rest = rest_of(job, &batch)?;
    let mut whole = Layout {
        version: 1,
        units: job.units,
        sheets: vec![],
        placements: vec![],
    };
    let stock_id = &job.stocks[0].id;
    for round in 0..batch.times {
        for (i, held) in batch.kept.iter().enumerate() {
            let id = format!("repeat-{round}-{i}");
            whole.placements.extend(held.iter().map(|p| Placement {
                sheet_id: id.clone(),
                ..p.clone()
            }));
            whole.sheets.push(Sheet {
                id,
                stock_id: stock_id.clone(),
            });
        }
    }
    if !rest.parts.is_empty() {
        let now = clock.now();
        let until = now + (finish - now).max(0.0) * 0.1;
        let Some(last) = construct(&rest, options, clock, until, finish)? else {
            return Ok(None);
        };
        whole.sheets.extend(last.sheets);
        whole.placements.extend(last.placements);
    }
    let mut copies = std::collections::HashMap::<String, u32>::new();
    for p in &mut whole.placements {
        let next = copies.entry(p.part_id.clone()).or_default();
        p.copy_index = *next;
        *next += 1;
    }
    Ok(Some(whole))
}

/// What of the order the repeated sheets do not hold.
fn rest_of(job: &Job, batch: &Batch) -> Result<Job> {
    let mut rest = job.clone();
    for p in batch.kept.iter().flatten() {
        let part = rest.parts.iter_mut().find(|part| part.id == p.part_id);
        let part = part.context("a part of the batch is not in the job")?;
        part.quantity -= batch.times;
    }
    rest.parts.retain(|p| p.quantity > 0);
    Ok(rest)
}

/// A complete, valid first layout, or `None`.
fn construct(
    job: &Job,
    options: Options,
    clock: &Clock,
    until: f64,
    finish: f64,
) -> Result<Option<Layout>> {
    if clock.now() >= finish {
        return Ok(None);
    }
    let (seed, seconds) = (options.seed, options.seconds);
    let made = warm_start(job, seed, clock, until, finish, seconds, None, Fit::Require);
    Ok(made
        .ok()
        .filter(|made| made.best.complete && made.validation.valid)
        .map(|made| made.best.layout))
}

/// One of `times` equal parts of an order, without the copies that do not divide.
fn share_of(order: &Job, times: u32) -> Job {
    let mut job = order.clone();
    job.parts.retain_mut(|p| {
        p.quantity /= times;
        p.quantity > 0
    });
    job
}

/// Search a job until `finish`, and give what its sheets hold, without the emptiest.
fn search(
    job: &Job,
    options: Options,
    clock: &Clock,
    finish: f64,
) -> Result<Option<Vec<Vec<Placement>>>> {
    let now = clock.now();
    let until = now + (finish - now) * options.warm_fraction;
    let Some(layout) = construct(job, options, clock, until, finish)? else {
        return Ok(None);
    };
    let model = Model::new(job)?;
    let report = validate(job, &layout)?;
    clock.validated(job, &layout);
    let sheets = model.sheets_of(&layout)?;
    let mut search = Search {
        model: &model,
        rng: Xoshiro256PlusPlus::seed_from_u64(options.seed),
        clock: clock.clone(),
        best: (layout, report, clock.now()),
        history: vec![],
        stats: Stats::default(),
        progress: |_: &Progress, _: &dyn Fn() -> Option<Layout>| {},
        check_cost: 0.0,
        check_every: (options.seconds * 0.1).max(5.0),
    };
    search.window_search(sheets, finish, options.compress_fraction, options.window)?;
    let layout = search.best.0;
    let mut sheets: Vec<(f64, Vec<Placement>)> = (layout.sheets.iter())
        .map(|sheet| {
            let on = layout.placements.iter().filter(|p| p.sheet_id == sheet.id);
            let held: Vec<_> = on.cloned().collect();
            let parts = held
                .iter()
                .filter_map(|p| job.parts.iter().find(|part| part.id == p.part_id));
            (parts.map(area_of).sum(), held)
        })
        .collect();
    sheets.sort_by(|a, b| b.0.total_cmp(&a.0));
    sheets.pop();
    let kept: Vec<_> = sheets.into_iter().map(|(_, held)| held).collect();
    Ok((!kept.is_empty()).then_some(kept))
}
