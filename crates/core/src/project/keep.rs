//! Nesting around kept placements (`Request::keep`).
//!
//! The kept parts stay where they are. On their sheets they become
//! keep-out areas, as sheet defects are, and the ordinary search places the
//! remaining copies around them: first on the kept sheets, then on further
//! sheets. The merged layout is checked against the original job by the
//! independent validator, as every result is.
//!
//! A kept sheet is searched as if any number of sheets had its kept parts.
//! That is the one-size job the whole search handles, sheet removal and
//! compression included, and its fullest sheet is what the kept sheet takes.
//!
//! Sheets to use first (`RequestSheet::use_first`) are one more step: they are
//! filled after the kept sheets and before the others, with or without kept parts.
use std::collections::HashSet;

use super::cutting::ProgressCallback;
use super::*;
use crate::clock::Timing;
use crate::construct::{Unfit, misfits};
use crate::control::{Interrupted, Stop, StopReason};
use crate::curves::part_area;
use crate::sheets::{Incomplete, NoLayout, Options, Progress, SheetResult, Stats};
use jagua_rs::Instant;
use nestbolt_validator::Footprint;
use nestbolt_validator::job::{Layout, Placement, Sheet, validate};

/// The kept layout plus what the search has added to it so far.
#[derive(Clone)]
struct Merged {
    layout: Layout,
    /// Copy indexes still to place, per part id; the lowest is taken first.
    free: HashMap<String, Vec<u32>>,
    /// Derived stock id of each kept sheet, and that sheet's id.
    kept: HashMap<String, String>,
    next_sheet: usize,
}

impl Merged {
    fn left(&self) -> usize {
        self.free.values().map(Vec::len).sum()
    }

    /// Add a search result over derived stocks: its placements take the free
    /// copy indexes, kept stocks map back to their sheets and other sheets get
    /// ids the layout does not use yet.
    fn absorb(&mut self, found: &Layout) -> Result<()> {
        let mut names: HashMap<&str, String> = HashMap::new();
        for sheet in &found.sheets {
            let id = match self.kept.get(&sheet.stock_id) {
                Some(id) => id.clone(),
                None => {
                    let id = loop {
                        let id = format!("sheet-{}", self.next_sheet);
                        self.next_sheet += 1;
                        if !self.layout.sheets.iter().any(|s| s.id == id) {
                            break id;
                        }
                    };
                    self.layout.sheets.push(Sheet {
                        id: id.clone(),
                        stock_id: sheet.stock_id.clone(),
                    });
                    id
                }
            };
            names.insert(&sheet.id, id);
        }
        for p in &found.placements {
            let copy_index = self
                .free
                .get_mut(&p.part_id)
                .and_then(Vec::pop)
                .context("the search placed more copies than were left to place")?;
            self.layout.placements.push(Placement {
                part_id: p.part_id.clone(),
                copy_index,
                sheet_id: names
                    .get(p.sheet_id.as_str())
                    .context("the search placed a part on an unknown sheet")?
                    .clone(),
                transform: p.transform,
            });
        }
        Ok(())
    }
}

/// Where one search places copies.
#[derive(Clone, Copy)]
struct Target<'a> {
    stocks: &'a [Stock],
    mode: Mode,
    /// Stocks without kept parts, so their sheets are new ones.
    fresh: bool,
    /// Keep only the fullest sheet of the result.
    fullest: bool,
    /// Parts left out of this search.
    skip: &'a HashSet<String>,
}

/// `base` with the copies still to place, on the target's stocks.
fn derived(base: &Job, free: &HashMap<String, Vec<u32>>, target: Target<'_>) -> Job {
    let mut job = base.clone();
    job.parts.retain_mut(|p| {
        p.quantity = free.get(&p.id).map_or(0, |copies| copies.len() as u32);
        p.quantity > 0 && !target.skip.contains(&p.id)
    });
    job.stocks = target.stocks.to_vec();
    job.mode = target.mode;
    job
}

/// The sheet of `found` that holds the most part area, with its placements.
fn fullest(job: &Job, found: &Layout) -> Layout {
    let area = |sheet: &Sheet| -> f64 {
        found
            .placements
            .iter()
            .filter(|p| p.sheet_id == sheet.id)
            .filter_map(|p| job.parts.iter().find(|q| q.id == p.part_id))
            .map(part_area)
            .sum()
    };
    let best = found.sheets.iter().map(|s| (area(s), s)).fold(
        None,
        |best: Option<(f64, &Sheet)>, next| match best {
            Some(best) if best.0 >= next.0 => Some(best),
            _ => Some(next),
        },
    );
    let mut only = found.clone();
    only.sheets.retain(|s| best.is_some_and(|b| b.1.id == s.id));
    only.placements
        .retain(|p| best.is_some_and(|b| b.1.id == p.sheet_id));
    only
}

/// The area inside a sheet's margins or outline, less its defects.
pub(super) fn usable_area(stock: &Stock) -> f64 {
    let polygons = |p: &[nestbolt_validator::Polygon]| -> f64 {
        p.iter().map(crate::curves::polygon_area).sum()
    };
    let open = if stock.outline.is_empty() {
        (stock.width - stock.margins.left - stock.margins.right)
            * (stock.height - stock.margins.bottom - stock.margins.top)
    } else {
        polygons(&stock.outline)
    };
    open - polygons(&stock.defects)
}

/// Whether the search ended before its first layout: out of time, or stopped.
fn ended_early(error: &anyhow::Error) -> bool {
    error.is::<Interrupted>()
}

/// The searches of one request, which share its budget and progress callback.
struct Run<'a, 'p> {
    prepared: &'a PreparedRequest,
    options: Options<'a>,
    started: Instant,
    progress: &'a mut ProgressCallback<'p>,
    /// Search seconds used by earlier searches.
    spent: f64,
    work: f64,
    riders: u32,
    repeatable: bool,
    history: Vec<Progress>,
    last: Option<SheetResult>,
    /// The time ended before every part had been tried.
    cut_short: bool,
}

impl<'a> Run<'a, '_> {
    /// Once the nest is stopped by hand, what has a place by then is all there is.
    fn stopped(&self) -> bool {
        self.options.stop.is_some_and(Stop::is_stopped)
    }

    /// The share of the budget for the last search: on the clock, the time that is
    /// really left after the ones before it.
    fn rest(&self, share: f64) -> f64 {
        match self.options.timing {
            Timing::Work => share,
            Timing::Wall => {
                let spent = self.started.elapsed().as_secs_f64() / self.options.seconds;
                (1.0 - spent).max(0.05)
            }
        }
    }

    /// The options of a search that gets `share` of the budget. Building its first
    /// layout can take longer than that on a slow or busy computer. It then may
    /// take `patience` of the real time that is left for the whole nest, so that
    /// a search is not given up while there is time.
    fn options(&self, share: f64, patience: f64) -> Options<'a> {
        let elapsed = self.started.elapsed().as_secs_f64();
        let longer = |total: f64| (total * share).max((total - elapsed) * patience);
        let Options {
            seconds,
            first_layout_seconds,
            ..
        } = self.options;
        Options {
            seconds: seconds * share,
            time_limit: self.options.time_limit.or(Some(seconds)).map(longer),
            first_layout_seconds: (first_layout_seconds * share)
                .max((seconds.max(first_layout_seconds) - elapsed) * patience),
            ..self.options
        }
    }

    /// Search the copies still to place on the target with these options.
    fn search(
        &mut self,
        merged: &Merged,
        target: Target<'_>,
        options: Options,
    ) -> Result<SheetResult> {
        let fresh = target.fresh;
        let mut job = derived(&self.prepared.job, &merged.free, target);
        let mut collision = self
            .prepared
            .collision_job()
            .map(|c| derived(c, &merged.free, target));
        if !fresh && target.mode == Mode::All {
            // Kept parts are defects of their sheet. Its search takes the part
            // clearance of a sheet with defects, as a request's own defective
            // sheet does, so the sheet search can compact around them; the
            // merged layout is still checked against the request's job. Fill
            // modes keep their clearance (a one-design fill on a one-sheet
            // stock takes the count search, which checks it the same way).
            let defects = self.prepared.defect_clearance;
            for job in std::iter::once(&mut job).chain(collision.as_mut()) {
                job.clearance = job.clearance.max(defects);
            }
        }
        let before = self.spent;
        let sheets = merged.layout.sheets.len();
        let every_part = self.prepared.job.mode == Mode::All;
        let (progress, history) = (&mut *self.progress, &mut self.history);
        let started = Instant::now();
        let mut found = self.prepared.search(
            &job,
            collision.as_ref(),
            fresh,
            options,
            &mut |p, layout| {
                // Search figures count only the copies of this search; kept
                // sheets are in use whether or not it reaches them.
                let shown = Progress {
                    elapsed_seconds: before + p.elapsed_seconds,
                    stage: p.stage,
                    sheets: if fresh {
                        sheets + p.sheets
                    } else {
                        sheets.max(p.sheets)
                    },
                    material: if fresh {
                        sheets as f64 + p.material
                    } else {
                        (sheets as f64).max(p.material)
                    },
                };
                let preview = || {
                    let mut preview = merged.clone();
                    let found = layout()?;
                    if target.fullest {
                        preview.absorb(&fullest(&job, &found)).ok()?;
                    } else {
                        preview.absorb(&found).ok()?;
                    }
                    Some(preview)
                };
                if shown.stage != crate::sheets::FIRST {
                    history.push(shown);
                } else if every_part && preview().is_none_or(|p| p.left() > 0) {
                    // Copies are still to go on further sheets, so this is not a first layout yet.
                    return;
                }
                progress(&shown, &|| preview().map(|p| p.layout));
            },
        );
        match &mut found {
            Ok(result) => {
                self.spent += result.elapsed_seconds;
                self.work += result.work;
                self.repeatable &= result.repeatable;
            }
            // A part too large for the sheet is known before any search time is used.
            Err(error) if error.is::<Unfit>() => {}
            Err(_) => {
                // On the clock a search can end before its share of the budget,
                // or after it, for its first layout.
                self.spent += match options.timing {
                    Timing::Wall => started.elapsed().as_secs_f64(),
                    Timing::Work => options.seconds,
                };
                // A work budget that ended without a layout repeats unless the
                // real-time limit ended it.
                let limit = options.time_limit.unwrap_or(options.seconds);
                self.repeatable &= options.timing == Timing::Work
                    && started.elapsed().as_secs_f64() < 0.9 * limit
                    && !options.stop.is_some_and(Stop::is_stopped);
            }
        }
        let placed = match &mut found {
            Ok(result) => Some(result),
            Err(error) => error
                .downcast_mut::<Incomplete>()
                .map(|incomplete| &mut *incomplete.found),
        };
        if let Some(result) = placed.filter(|r| target.fullest && r.layout.sheets.len() > 1) {
            // Parts in holes are counted for the whole result only.
            result.layout = fullest(&job, &result.layout);
            result.riders = 0;
        }
        found
    }

    /// Fill the stocks to use first and take their sheets from `stocks`. Returns
    /// the part of the budget used, at most half of `share`.
    fn fill_first(
        &mut self,
        merged: &mut Merged,
        stocks: &mut Vec<Stock>,
        share: f64,
    ) -> Result<f64> {
        let first: Vec<Stock> = stocks
            .iter()
            .filter(|s| self.prepared.first.contains(&s.id))
            .cloned()
            .collect();
        if first.is_empty() || merged.left() == 0 || self.stopped() {
            return Ok(0.0);
        }
        let room: f64 = first
            .iter()
            .map(|s| usable_area(s) * f64::from(s.count.unwrap_or(1)))
            .sum();
        let job = &self.prepared.job;
        let waiting: f64 = job
            .parts
            .iter()
            .map(|p| part_area(p) * merged.free.get(&p.id).map_or(0, Vec::len) as f64)
            .sum();
        let none = HashSet::new();
        let target = |mode| Target {
            stocks: &first,
            mode,
            fresh: true,
            fullest: false,
            skip: &none,
        };
        let mut used = 0.0;
        let mut found = None;
        // What a search for every part had placed when it ended without some.
        let mut most: Option<SheetResult> = None;
        if job.mode == Mode::All && waiting <= room {
            // Everything may fit: this search also packs it tightly.
            let mine = 0.3 * share;
            let mut options = self.options(mine, 0.5);
            // Repeatable results stay what they were before a search went on
            // when its start left parts out.
            options.attempt = options.timing == Timing::Work;
            match self.search(merged, target(Mode::All), options) {
                Ok(result) => found = Some(result),
                Err(error) => {
                    most = error.downcast::<Incomplete>().ok().map(|i| *i.found);
                }
            }
            used += mine;
        }
        if found.is_none() {
            let mode = match job.mode {
                Mode::All => Mode::FillArea,
                mode => mode,
            };
            let mine = (0.5 * room / waiting.max(f64::MIN_POSITIVE)).clamp(0.1, 0.5) * share - used;
            let mine = mine.max(0.1 * share);
            let options = self.options(mine, 0.5);
            let covered = |result: &SheetResult| -> f64 {
                let area = |id: &str| job.parts.iter().find(|p| p.id == id).map(part_area);
                let placed = result.layout.placements.iter();
                placed.filter_map(|p| area(&p.part_id)).sum()
            };
            found = match (self.search(merged, target(mode), options), most) {
                (Ok(fill), Some(most))
                    if options.timing == Timing::Wall && covered(&most) > covered(&fill) =>
                {
                    Some(most)
                }
                (Ok(fill), _) => Some(fill),
                (Err(error), most) if ended_early(&error) => most,
                (Err(error), _) => return Err(error),
            };
            used += mine;
        }
        // Out of time before the first part: these sheets then wait with the others.
        let Some(found) = found else {
            return Ok(used);
        };
        for stock in stocks
            .iter_mut()
            .filter(|s| first.iter().any(|f| f.id == s.id))
        {
            let taken = found
                .layout
                .sheets
                .iter()
                .filter(|s| s.stock_id == stock.id);
            stock.count = stock.count.map(|n| n.saturating_sub(taken.count() as u32));
        }
        stocks.retain(|s| s.count != Some(0));
        self.keep(merged, found)?;
        Ok(used)
    }

    fn keep(&mut self, merged: &mut Merged, result: SheetResult) -> Result<()> {
        merged.absorb(&result.layout)?;
        self.riders += result.riders;
        self.last = Some(result);
        Ok(())
    }

    /// The last search: `found`, or what it had placed when its time ended.
    fn keep_last(&mut self, merged: &mut Merged, found: Result<SheetResult>) -> Result<()> {
        match found.map_err(|error| error.downcast::<Incomplete>()) {
            Ok(result) => self.keep(merged, result),
            Err(Ok(incomplete)) => self.keep(merged, *incomplete.found),
            // With nothing on any sheet there is no layout to give back.
            Err(Err(error)) if ended_early(&error) && !merged.layout.placements.is_empty() => {
                self.cut_short = true;
                Ok(())
            }
            Err(Err(error)) => Err(error),
        }
    }
}

/// Give kept copies numbered past the requested quantity free numbers below
/// it: part of an earlier layout may keep only its later copies.
fn renumber(job: &Job, keep: &mut Layout) -> Result<()> {
    for part in &job.parts {
        let mut mine: Vec<_> = keep
            .placements
            .iter_mut()
            .filter(|p| p.part_id == part.id)
            .collect();
        ensure!(
            mine.len() <= part.quantity as usize,
            "keep has {} copies of {}, but the request asks for {}; quantities include the kept copies",
            mine.len(),
            part.id,
            part.quantity
        );
        let taken: HashSet<u32> = mine.iter().map(|p| p.copy_index).collect();
        let mut free = (0..part.quantity).filter(|i| !taken.contains(i));
        for p in mine.iter_mut().filter(|p| p.copy_index >= part.quantity) {
            p.copy_index = free.next().context("keep repeats a copy")?;
        }
    }
    Ok(())
}

/// Nest around `keep`. The parts in `left_out` fit no sheet and are not searched. A
/// result without every part is an [`Incomplete`] error.
pub(super) fn optimize(
    prepared: &PreparedRequest,
    keep: &Layout,
    left_out: &HashSet<String>,
    options: Options,
    progress: &mut ProgressCallback<'_>,
) -> Result<(SheetResult, CuttingReport)> {
    nest(prepared, keep, left_out, options, progress).map_err(|mut error| {
        // Said about the whole nest, not about one of its searches.
        if let Some(none) = error.downcast_mut::<NoLayout>() {
            none.seconds = options.seconds;
        }
        error
    })
}

fn nest(
    prepared: &PreparedRequest,
    keep: &Layout,
    left_out: &HashSet<String>,
    options: Options,
    progress: &mut ProgressCallback<'_>,
) -> Result<(SheetResult, CuttingReport)> {
    let job = &prepared.job;
    let mode = job.mode;
    options.validate()?;
    ensure!(
        prepared.placement_anchor.is_none(),
        "keep cannot be combined with placement_anchor: anchoring would move the kept parts"
    );
    ensure!(
        keep.units == job.units,
        "keep: a kept layout uses millimetres, as the layout of a nest result does"
    );
    // Sheets without a kept part are not kept.
    let mut keep = keep.clone();
    keep.sheets
        .retain(|s| keep.placements.iter().any(|p| p.sheet_id == s.id));
    for id in &prepared.cut {
        ensure!(
            keep.sheets.iter().any(|s| s.id == *id),
            "cut_sheets names {id:?}, but keep has no parts on a sheet of that name"
        );
    }
    renumber(job, &mut keep)?;
    // Every rule of a layout except completeness: the rest is still to place.
    let check = validate(&crate::sheets::without_quota(job), &keep)?;
    if !check.valid {
        let shown: Vec<&str> = check
            .violations
            .iter()
            .take(3)
            .map(|v| v.message.as_str())
            .collect();
        anyhow::bail!(
            "keep is not a valid layout for this request ({} violation{}): {}",
            check.violation_count,
            if check.violation_count == 1 { "" } else { "s" },
            shown.join("; ")
        );
    }

    // Kept shapes come from the job the search collides with, so reserved
    // lead space around a kept part stays clear as well.
    let shapes = prepared.collision_job().unwrap_or(job);
    let mut free: HashMap<String, Vec<u32>> = job
        .parts
        .iter()
        .filter(|p| !left_out.contains(&p.id))
        .map(|p| (p.id.clone(), (0..p.quantity).rev().collect()))
        .collect();
    for p in &keep.placements {
        if let Some(copies) = free.get_mut(&p.part_id) {
            copies.retain(|c| *c != p.copy_index);
        }
    }
    let mut kept_stocks = vec![];
    let mut kept = HashMap::new();
    let mut kept_free_area = vec![];
    for (i, sheet) in keep.sheets.iter().enumerate() {
        if prepared.cut.contains(&sheet.id) {
            continue;
        }
        let mut stock = shapes
            .stocks
            .iter()
            .find(|s| s.id == sheet.stock_id)
            .context("keep: unknown stock")?
            .clone();
        let mut id = format!("kept-{}", i + 1);
        while shapes.stocks.iter().any(|s| s.id == id) {
            id.push('+');
        }
        let mut open = usable_area(&stock);
        for p in keep.placements.iter().filter(|p| p.sheet_id == sheet.id) {
            let part = shapes
                .parts
                .iter()
                .find(|q| q.id == p.part_id)
                .context("keep: unknown part")?;
            let placed = Footprint::from_polygons(&part.geometry, shapes.units, p.transform)?;
            open -= placed.area();
            stock.defects.extend(placed.polygons()?);
        }
        stock.id = id.clone();
        stock.count = Some(1);
        kept.insert(id, sheet.id.clone());
        kept_stocks.push(stock);
        kept_free_area.push(open.max(0.0));
    }
    let mut free_stocks: Vec<Stock> = shapes
        .stocks
        .iter()
        .filter_map(|s| {
            let used = keep.sheets.iter().filter(|k| k.stock_id == s.id).count() as u32;
            let mut stock = s.clone();
            if let (Some(count), true) = (s.count, used > 0) {
                stock.count = Some(count.saturating_sub(used));
                if stock.count == Some(0) {
                    return None;
                }
            }
            Some(stock)
        })
        .collect();

    let given = keep.placements.len();
    let mut merged = Merged {
        layout: keep,
        free,
        kept,
        next_sheet: 0,
    };
    let mut run = Run {
        prepared,
        options,
        started: Instant::now(),
        progress,
        spent: 0.0,
        work: 0.0,
        riders: 0,
        repeatable: options.timing == Timing::Work,
        history: vec![],
        last: None,
        cut_short: false,
    };
    let mut full = None;
    if merged.left() > 0 {
        let waiting = || {
            job.parts
                .iter()
                .filter_map(|p| Some((part_area(p), merged.free.get(&p.id)?.len())))
                .filter(|(_, copies)| *copies > 0)
        };
        let left_area: f64 = waiting().map(|(area, copies)| area * copies as f64).sum();
        let open: f64 = kept_free_area.iter().sum();
        let none = HashSet::new();
        let mut share = 1.0;
        if mode == Mode::All {
            // The kept sheets take up to half the budget, by the area they can hold.
            let kept_share = if left_area <= open {
                0.5
            } else {
                (0.5 * open / left_area).clamp(0.1, 0.5)
            };
            for (stock, &room) in kept_stocks.iter().zip(&kept_free_area) {
                // A part larger than the open area of this sheet cannot go on it.
                let mut skip: HashSet<String> = job
                    .parts
                    .iter()
                    .filter(|p| part_area(p) > room)
                    .map(|p| p.id.clone())
                    .collect();
                let mine = kept_share * room / open.max(f64::MIN_POSITIVE);
                let mut any = stock.clone();
                any.count = None;
                loop {
                    let waiting = job.parts.iter().any(|p| {
                        !skip.contains(&p.id)
                            && merged.free.get(&p.id).is_some_and(|c| !c.is_empty())
                    });
                    if !waiting || mine <= 0.0 || run.stopped() {
                        break;
                    }
                    let target = Target {
                        stocks: std::slice::from_ref(&any),
                        mode: Mode::All,
                        fresh: false,
                        fullest: true,
                        skip: &skip,
                    };
                    // The last search needs time as well, so all kept sheets
                    // together leave it half.
                    let patience = 0.5 * room / open.max(f64::MIN_POSITIVE);
                    let options = run.options(mine, patience);
                    match run.search(&merged, target, options) {
                        Ok(result) => {
                            share -= mine;
                            run.keep(&mut merged, result)?;
                        }
                        Err(error) => {
                            let unfit = error.downcast_ref::<Unfit>().map(|u| u.part.clone());
                            if let Some(part) = unfit
                                && skip.insert(part)
                            {
                                continue;
                            }
                            // No layout of every copy in that time: the sheet
                            // takes what a filling search can place on it, or
                            // else what this search had placed.
                            let placed = error.downcast::<Incomplete>().ok();
                            let fill = 0.4 * mine;
                            share -= mine + fill;
                            let target = Target {
                                stocks: std::slice::from_ref(stock),
                                mode: Mode::FillArea,
                                fresh: false,
                                fullest: false,
                                skip: &skip,
                            };
                            let options = run.options(fill, patience);
                            let filled = run.search(&merged, target, options).ok();
                            if let Some(result) = filled.or(placed.map(|p| *p.found)) {
                                run.keep(&mut merged, result)?;
                            }
                        }
                    }
                    break;
                }
            }
            share -= run.fill_first(&mut merged, &mut free_stocks, share)?;
            if merged.left() > 0 && free_stocks.is_empty() {
                full = Some(if prepared.first.is_empty() {
                    "the kept sheets"
                } else {
                    "the kept sheets and the ones to use first"
                });
            } else if merged.left() > 0 {
                let mut target = Target {
                    stocks: &free_stocks,
                    mode,
                    fresh: true,
                    fullest: false,
                    skip: &none,
                };
                // A part that fits only the sheets before these had its chance there.
                let rest = derived(shapes, &merged.free, target);
                let none_of_these: HashSet<String> = misfits(&rest)?
                    .into_iter()
                    .map(|index| rest.parts[index].id.clone())
                    .collect();
                target.skip = &none_of_these;
                if none_of_these.len() < rest.parts.len() && !run.stopped() {
                    let options = run.options(run.rest(share), 1.0);
                    let found = run.search(&merged, target, options);
                    run.keep_last(&mut merged, found)?;
                }
            }
        } else {
            share -= run.fill_first(&mut merged, &mut free_stocks, share)?;
            let stocks: Vec<Stock> = kept_stocks.iter().chain(&free_stocks).cloned().collect();
            let target = Target {
                stocks: &stocks,
                mode,
                fresh: false,
                fullest: false,
                skip: &none,
            };
            if merged.left() > 0 && !stocks.is_empty() && !run.stopped() {
                let options = run.options(run.rest(share), 1.0);
                let found = run.search(&merged, target, options);
                run.keep_last(&mut merged, found)?;
            }
        }
    }

    let stopped = run.stopped() && merged.left() > 0;
    if stopped && merged.layout.placements.len() == given {
        return Err(Interrupted(StopReason::Cancelled).into());
    }
    let report = prepared.report(&merged.layout)?;
    // The result can lack parts, and must be right in every other way.
    let check = if report.validation.valid {
        report.validation.clone()
    } else {
        validate(&crate::sheets::without_quota(job), &merged.layout)?
    };
    ensure!(check.valid, "final layout failed independent validation");
    let metrics = check.metrics.context("missing material metrics")?;
    let Run {
        spent,
        work,
        mut riders,
        mut repeatable,
        mut history,
        last,
        cut_short,
        ..
    } = run;
    repeatable &= !stopped;
    if let Some(sheets) = &report.common_line {
        riders = sheets.iter().map(|s| s.parts_in_holes).sum();
    }
    history.push(Progress {
        elapsed_seconds: spent,
        stage: "keep",
        sheets: metrics.sheets_used,
        material: metrics.normalized_material,
    });
    let result = match last {
        Some(last) => SheetResult {
            seconds: options.seconds,
            riders,
            layout: merged.layout,
            validation: report.validation.clone(),
            history,
            accepted_at_seconds: spent - last.elapsed_seconds + last.accepted_at_seconds,
            elapsed_seconds: spent,
            work,
            repeatable,
            cut_short: cut_short || last.cut_short,
            ..last
        },
        // Nothing was left to place: the kept layout is the result.
        None => SheetResult {
            algorithm: "nestbolt-sheet-separator-v1",
            seed: options.seed,
            seconds: options.seconds,
            warm_start: metrics,
            unsupported: None,
            riders,
            layout: merged.layout,
            validation: report.validation.clone(),
            history,
            stats: Stats::default(),
            accepted_at_seconds: 0.0,
            elapsed_seconds: 0.0,
            work: 0.0,
            counts: Default::default(),
            repeatable,
            cut_short,
        },
    };
    if !report.validation.valid {
        let incomplete = Incomplete {
            seconds: options.seconds,
            found: Box::new(result),
            full,
        };
        return Err(incomplete.or_stopped(options.stop));
    }
    Ok((result, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn svg(shapes: &str) -> Library {
        let text = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">{shapes}</svg>"#
        );
        Library::import(&[("part.svg".into(), text)], &ImportOptions::default()).unwrap()
    }

    fn request(value: Value) -> Request {
        serde_json::from_value(value).unwrap()
    }

    fn options(seed: u64) -> Options<'static> {
        Options {
            timing: Timing::Work,
            seconds: 0.5,
            time_limit: Some(60.0),
            seed,
            ..Default::default()
        }
    }

    fn nest(library: &Library, request: &Request) -> Result<(SheetResult, CuttingReport)> {
        request.prepare(library)?.optimize(options(0), |_, _| {})
    }

    fn with_keep(request: &Request, keep: &Layout) -> Request {
        let mut next = request.clone();
        next.keep = Some(keep.clone());
        next
    }

    /// Kept placements are in the result unchanged, with their sheet.
    fn assert_kept(keep: &Layout, found: &Layout) {
        for k in &keep.placements {
            let same = found
                .placements
                .iter()
                .find(|p| p.part_id == k.part_id && p.copy_index == k.copy_index)
                .unwrap_or_else(|| panic!("{} #{} is missing", k.part_id, k.copy_index));
            assert_eq!(same.sheet_id, k.sheet_id);
            assert_eq!(
                serde_json::to_value(same.transform).unwrap(),
                serde_json::to_value(k.transform).unwrap()
            );
        }
    }

    fn squares(quantity: u32, sheet: Value) -> (Library, Request) {
        let library = svg(r#"<rect width="20" height="20"/>"#);
        let request = request(json!({
            "parts": [{"id": "part-1", "quantity": quantity, "rotations": {"kind": "list", "degrees": [0]}}],
            "sheets": [sheet], "spacing_mm": 2, "edge_spacing_mm": 1
        }));
        (library, request)
    }

    #[test]
    fn nothing_is_added_to_a_sheet_that_is_already_cut() {
        let sheet = json!({"id": "sheet", "width_mm": 100, "height_mm": 50});
        let (library, first) = squares(1, sheet.clone());
        let (done, _) = nest(&library, &first).unwrap();
        for mode in ["all", "fill_area"] {
            let (_, mut request) = squares(3, sheet.clone());
            request.mode = serde_json::from_value(json!(mode)).unwrap();
            if mode == "fill_area" {
                request.sheets[0].count = Some(2);
            }
            request.keep = Some(done.layout.clone());
            let on_first = |request: &Request| {
                let (found, _) = nest(&library, request).unwrap();
                assert_eq!(found.layout.placements.len(), 3, "{mode}");
                assert_kept(&done.layout, &found.layout);
                let on = |p: &&Placement| p.sheet_id == done.layout.sheets[0].id;
                found.layout.placements.iter().filter(on).count()
            };
            // Without the setting they join the kept part.
            assert_eq!(on_first(&request), 3, "{mode}");
            let cut = vec![done.layout.sheets[0].id.clone()];
            request.keep_cut_sheets(done.layout.clone(), cut).unwrap();
            assert_eq!(on_first(&request), 1, "{mode}");
        }
        let (_, mut request) = squares(3, sheet);
        let wrong = request.keep_cut_sheets(done.layout.clone(), vec!["sheet-7".into()]);
        assert!(wrong.unwrap_err().to_string().contains("it has sheet-0"));
        request.cut_sheets = vec!["sheet-0".into()];
        let error = nest(&library, &request).unwrap_err().to_string();
        assert!(error.contains("cut_sheets needs keep"), "{error}");
    }

    #[test]
    fn a_later_sheet_can_be_the_cut_one() {
        // Two squares fill a sheet. Keeping only the second one's copies, 2 and 3,
        // in a request for three leaves copy 3 without a number of its own.
        let sheet = json!({"id": "sheet", "width_mm": 46, "height_mm": 24});
        let (library, first) = squares(4, sheet.clone());
        let (done, _) = nest(&library, &first).unwrap();
        assert_eq!(done.layout.sheets.len(), 2);
        let last = done.layout.placements.iter().find(|p| p.copy_index == 3);
        let cut = last.unwrap().sheet_id.clone();
        let (_, mut request) = squares(3, sheet);
        request
            .keep_cut_sheets(done.layout.clone(), vec![cut.clone()])
            .unwrap();
        let (found, _) = nest(&library, &request).unwrap();
        let on_cut = found.layout.placements.iter().filter(|p| p.sheet_id == cut);
        assert_eq!((on_cut.count(), found.layout.placements.len()), (2, 3));
        let files = library.export_files(&request, &found.layout, Some("dxf"), None);
        let names: Vec<_> = files.unwrap().into_iter().map(|f| f.name).collect();
        assert_eq!(names.len(), 1);
        assert_ne!(names[0], format!("{cut}.dxf"));
        request.parts[0].quantity = 1;
        let error = nest(&library, &request).unwrap_err().to_string();
        assert!(error.contains("keep has 2 copies of part-1"), "{error}");
    }

    #[test]
    fn a_short_budget_still_fills_a_kept_sheet() {
        // Each kept sheet gets a share of the budget. Before, a share of a
        // quarter of a second or less placed nothing, and the run failed.
        let sheet = json!({"id": "sheet", "width_mm": 100, "height_mm": 50});
        let (library, first) = squares(1, sheet.clone());
        let (kept, _) = nest(&library, &first).unwrap();
        let (_, request) = squares(12, sheet);
        let short = Options {
            seconds: 0.5,
            ..Default::default()
        };
        let request = with_keep(&request, &kept.layout);
        let prepared = request.prepare(&library).unwrap();
        let (found, _) = prepared.optimize(short, |_, _| {}).unwrap();
        assert_kept(&kept.layout, &found.layout);
        assert_eq!(found.layout.placements.len(), 12);
        let id = &kept.layout.sheets[0].id;
        let on_kept = |p: &&Placement| &p.sheet_id == id;
        assert!(found.layout.placements.iter().filter(on_kept).count() > 1);
    }

    fn subset(layout: &Layout, keep: impl Fn(&Placement) -> bool) -> Layout {
        let mut kept = layout.clone();
        kept.placements.retain(|p| keep(p));
        kept
    }

    #[test]
    fn kept_parts_stay_and_the_rest_nest_around_them_on_the_same_sheet() {
        let (library, request) = squares(6, json!({"width_mm": 100, "height_mm": 100}));
        let (first, _) = nest(&library, &request).unwrap();
        assert_eq!(first.layout.sheets.len(), 1);
        let keep = subset(&first.layout, |p| p.copy_index < 2);
        let (found, report) = nest(&library, &with_keep(&request, &keep)).unwrap();
        assert!(report.validation.valid && found.validation.valid);
        assert!(found.repeatable);
        assert_eq!(found.layout.placements.len(), 6);
        assert_eq!(found.layout.sheets.len(), 1);
        assert_kept(&keep, &found.layout);
        let metrics = found.validation.metrics.as_ref().unwrap();
        assert_eq!((metrics.placed_parts, metrics.requested_parts), (6, 6));
        // The same request, seed and budget repeat.
        let (again, _) = nest(&library, &with_keep(&request, &keep)).unwrap();
        assert_eq!(
            serde_json::to_value(&found.layout).unwrap(),
            serde_json::to_value(&again.layout).unwrap()
        );
    }

    #[test]
    fn a_part_spacing_larger_than_the_edge_spacing_is_kept_from_kept_parts() {
        let library = svg(r#"<rect width="20" height="20"/>"#);
        let request = request(json!({
            "parts": [{"id": "part-1", "quantity": 9, "rotations": {"kind": "list", "degrees": [0]}}],
            "sheets": [{"width_mm": 76, "height_mm": 76}], "spacing_mm": 8, "edge_spacing_mm": 0
        }));
        // One kept square in the middle of the sheet: 28 mm free on each side
        // holds one more square with its 8 mm gap, and nothing closer.
        let keep: Layout = serde_json::from_value(json!({
            "version": 1, "units": "mm", "sheets": [{"id": "a", "stock_id": "sheet-type-1"}],
            "placements": [{"part_id": "part-1", "copy_index": 4, "sheet_id": "a",
                "transform": {"translation": [28.0, 28.0], "rotation_radians": 0.0, "mirrored": false}}]
        }))
        .unwrap();
        let (found, report) = nest(&library, &with_keep(&request, &keep)).unwrap();
        assert!(report.validation.valid);
        assert_kept(&keep, &found.layout);
        assert_eq!(found.layout.placements.len(), 9);
        // Copy 4 is taken; the others are used once each.
        let mut copies: Vec<u32> = found
            .layout
            .placements
            .iter()
            .map(|p| p.copy_index)
            .collect();
        copies.sort_unstable();
        assert_eq!(copies, (0..9).collect::<Vec<_>>());
    }

    #[test]
    fn copies_that_do_not_fit_the_kept_sheet_go_to_new_sheets() {
        let (library, request) = squares(4, json!({"width_mm": 50, "height_mm": 50}));
        let (first, _) = nest(&library, &request).unwrap();
        assert_eq!(first.layout.sheets.len(), 1);
        let mut more = request.clone();
        more.parts[0].quantity = 9;
        let (found, report) = nest(&library, &with_keep(&more, &first.layout)).unwrap();
        assert!(report.validation.valid);
        assert_kept(&first.layout, &found.layout);
        assert_eq!(found.layout.placements.len(), 9);
        assert_eq!(found.layout.sheets.len(), 3);
        // The kept sheet keeps its id; new sheets take ids that are free.
        let ids: Vec<&str> = found.layout.sheets.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids[0], first.layout.sheets[0].id);
        assert_eq!(
            ids.iter().collect::<std::collections::HashSet<_>>().len(),
            3
        );
    }

    #[test]
    fn a_first_layout_around_kept_parts_holds_every_part() {
        // A part spacing below the edge spacing keeps the separator off a kept sheet, so its search reported
        // nothing before; its first layout lacks the copies that overflow, and less material made it look better.
        let (library, mut request) = squares(4, json!({"width_mm": 50, "height_mm": 50}));
        (request.spacing_mm, request.edge_spacing_mm) = (1.0, 2.0);
        let (first, _) = nest(&library, &request).unwrap();
        assert_eq!(first.layout.sheets.len(), 1);
        let keep = subset(&first.layout, |p| p.copy_index < 2);
        for (quantity, overflows) in [(4, false), (9, true)] {
            let mut more = with_keep(&request, &keep);
            more.parts[0].quantity = quantity;
            let prepared = more.prepare(&library).unwrap();
            let mut firsts = vec![];
            let mut progress = |p: &Progress, layout: &dyn Fn() -> Option<Layout>| {
                if p.stage == crate::sheets::FIRST {
                    let layout = layout().unwrap();
                    assert!(validate(&prepared.job, &layout).unwrap().valid);
                    firsts.push(layout.placements.len());
                }
            };
            let (found, _) = prepared.optimize(options(0), &mut progress).unwrap();
            assert_eq!(found.layout.sheets.len() > 1, overflows);
            assert!(!firsts.is_empty());
            assert!(firsts.iter().all(|&n| n == quantity as usize), "{firsts:?}");
        }
    }

    #[test]
    fn a_sheet_count_includes_the_kept_sheets() {
        let (library, request) = squares(4, json!({"width_mm": 50, "height_mm": 50, "count": 1}));
        let (first, _) = nest(&library, &request).unwrap();
        let mut more = request.clone();
        more.parts[0].quantity = 5;
        let error = nest(&library, &with_keep(&more, &first.layout)).unwrap_err();
        let said = format!("{error:#}");
        assert!(
            said.starts_with("not every part fits on the kept sheets"),
            "{said}"
        );
        assert!(said.contains("Missing: 1 × part-1"), "{said}");
        more.sheets[0].count = Some(2);
        let (found, _) = nest(&library, &with_keep(&more, &first.layout)).unwrap();
        assert_eq!(found.layout.sheets.len(), 2);
        assert_kept(&first.layout, &found.layout);
    }

    #[test]
    fn a_complete_kept_layout_is_returned_as_it_is() {
        let (library, request) = squares(4, json!({"width_mm": 50, "height_mm": 50}));
        let (first, _) = nest(&library, &request).unwrap();
        let (found, report) = nest(&library, &with_keep(&request, &first.layout)).unwrap();
        assert!(report.validation.valid);
        assert_eq!(
            serde_json::to_value(&found.layout).unwrap(),
            serde_json::to_value(&first.layout).unwrap()
        );
    }

    #[test]
    fn an_invalid_keep_is_refused_with_its_violations() {
        let (library, request) = squares(4, json!({"width_mm": 50, "height_mm": 50}));
        let (first, _) = nest(&library, &request).unwrap();
        let mut overlapping = first.layout.clone();
        overlapping.placements[1].transform = overlapping.placements[0].transform;
        let error = nest(&library, &with_keep(&request, &overlapping)).unwrap_err();
        assert!(
            format!("{error:#}").contains("keep is not a valid layout for this request"),
            "{error:#}"
        );
        let mut anchored = with_keep(&request, &first.layout);
        anchored.placement_anchor = PlacementAnchor::BottomLeft;
        let error = nest(&library, &anchored).unwrap_err();
        assert!(
            format!("{error:#}").contains("placement_anchor"),
            "{error:#}"
        );
    }

    #[test]
    fn fill_modes_place_what_fits_around_the_kept_parts() {
        let (library, mut request) =
            squares(4, json!({"width_mm": 50, "height_mm": 50, "count": 1}));
        let (first, _) = nest(&library, &request).unwrap();
        let keep = subset(&first.layout, |p| p.copy_index == 0);
        request.mode = Mode::FillArea;
        request.parts[0].quantity = 7;
        let (found, report) = nest(&library, &with_keep(&request, &keep)).unwrap();
        assert!(report.validation.valid);
        assert_kept(&keep, &found.layout);
        assert_eq!(found.layout.sheets.len(), 1);
        assert_eq!(found.layout.placements.len(), 4);
    }

    #[test]
    fn lead_space_of_kept_parts_stays_clear() {
        let library = svg(r#"<rect width="20" height="20"/>"#);
        let request = request(json!({
            "parts": [{"id": "part-1", "quantity": 6, "rotations": {"kind": "list", "degrees": [0]}}],
            "sheets": [{"width_mm": 100, "height_mm": 100}], "spacing_mm": 2, "edge_spacing_mm": 1,
            "lead_in": {"kerf_mm": 0.2, "length_mm": 3, "style": "line",
                "outer_angle_degrees": 45, "hole_angle_degrees": 45}
        }));
        let (first, _) = nest(&library, &request).unwrap();
        let keep = subset(&first.layout, |p| p.copy_index < 3);
        let (found, report) = nest(&library, &with_keep(&request, &keep)).unwrap();
        assert!(report.validation.valid);
        assert_kept(&keep, &found.layout);
        assert_eq!(found.layout.placements.len(), 6);
        let leads = report.lead_in.as_ref().unwrap();
        assert_eq!(leads.reserved_contours, leads.expected_contours);
    }

    #[test]
    fn a_kept_sheet_is_searched_in_common_line_kerf_mode_with_a_curved_hole() {
        // Straight outers meet at one kerf, while the round hole's allowance
        // widens the edge clearance past it. Kept parts are defects of their
        // sheet, which the search keeps clear only up to the part clearance.
        let library = svg(r#"<rect width="20" height="20"/><circle cx="10" cy="10" r="4"/>"#);
        assert_eq!(library.parts.len(), 1);
        let request = request(json!({
            "parts": [{"id": "part-1", "quantity": 6, "rotations": {"kind": "list", "degrees": [0]}}],
            "sheets": [{"width_mm": 100, "height_mm": 100}], "edge_spacing_mm": 0.2,
            "common_line": {"kerf_mm": 0.2, "search_bonus": false}
        }));
        let prepared = request.prepare(&library).unwrap();
        assert!((prepared.job.clearance - 0.2).abs() < 1e-12);
        assert!(prepared.job.edge_clearance > prepared.job.clearance);
        let (first, _) = nest(&library, &request).unwrap();
        let keep = subset(&first.layout, |p| p.copy_index < 2);
        let (found, report) = nest(&library, &with_keep(&request, &keep)).unwrap();
        assert!(report.validation.valid && found.validation.valid);
        assert_kept(&keep, &found.layout);
        assert_eq!(found.layout.placements.len(), 6);
        assert_eq!(found.layout.sheets.len(), 1);
        // The kept sheet's search is not refused down to its warm start.
        assert_eq!(found.unsupported, None);
    }

    fn on_stock(layout: &Layout, stock: &str) -> usize {
        layout
            .placements
            .iter()
            .filter(|p| {
                let sheet = layout.sheets.iter().find(|s| s.id == p.sheet_id).unwrap();
                sheet.stock_id == stock
            })
            .count()
    }

    #[test]
    fn a_leftover_to_use_first_is_filled_before_a_sheet_that_holds_everything() {
        let library = svg(r#"<rect width="20" height="20"/>"#);
        let mut value = json!({
            "parts": [{"id": "part-1", "quantity": 12, "rotations": {"kind": "list", "degrees": [0]}}],
            "sheets": [{"id": "full", "width_mm": 200, "height_mm": 200},
                {"id": "leftover", "width_mm": 50, "height_mm": 50, "count": 2}],
            "spacing_mm": 2, "edge_spacing_mm": 1
        });
        let (plain, _) = nest(&library, &request(value.clone())).unwrap();
        let first = |value: &mut Value| value["sheets"][1]["use_first"] = json!(true);
        first(&mut value);
        let wanted = request(value.clone());
        let (found, report) = nest(&library, &wanted).unwrap();
        assert!(report.validation.valid && found.repeatable);
        assert_eq!(found.layout.placements.len(), 12);
        // Four squares fit on each 50 mm leftover.
        assert_eq!(on_stock(&found.layout, "leftover"), 8);
        assert_eq!(on_stock(&found.layout, "full"), 4);
        assert_eq!(found.layout.sheets.len(), 3);
        assert!(on_stock(&plain.layout, "leftover") < 8);
        let (again, _) = nest(&library, &wanted).unwrap();
        assert_eq!(
            serde_json::to_value(&found.layout).unwrap(),
            serde_json::to_value(&again.layout).unwrap()
        );

        // Everything fits on the leftovers: no other sheet is cut.
        value["parts"][0]["quantity"] = json!(3);
        let (few, _) = nest(&library, &request(value.clone())).unwrap();
        assert_eq!(on_stock(&few.layout, "leftover"), 3);
        assert_eq!(few.layout.sheets.len(), 1);

        // Fill modes use it first too, and may leave copies out.
        value["parts"][0]["quantity"] = json!(500);
        value["mode"] = json!("fill_area");
        value["sheets"][0]["count"] = json!(1);
        let (fill, report) = nest(&library, &request(value.clone())).unwrap();
        assert!(report.validation.valid);
        assert_eq!(on_stock(&fill.layout, "leftover"), 8);
        assert!(on_stock(&fill.layout, "full") > 50);

        // Marking every sheet says nothing about their order.
        value["sheets"][0]["use_first"] = json!(true);
        assert!(request(value).prepare(&library).unwrap().first.is_empty());
    }

    #[test]
    fn parts_too_large_for_the_first_sheet_go_on_the_others() {
        let library = svg(r#"<rect width="60" height="60"/><rect x="70" width="20" height="20"/>"#);
        let value = json!({
            "parts": [{"id": "part-1", "quantity": 1}, {"id": "part-2", "quantity": 4}],
            "sheets": [{"id": "leftover", "width_mm": 50, "height_mm": 50, "count": 1, "use_first": true},
                {"id": "full", "width_mm": 200, "height_mm": 200}],
            "spacing_mm": 2, "edge_spacing_mm": 1
        });
        let (found, _) = nest(&library, &request(value.clone())).unwrap();
        assert_eq!(on_stock(&found.layout, "leftover"), 4);
        assert_eq!(on_stock(&found.layout, "full"), 1);
        // Nothing fits on it: the others take everything.
        let mut large = value;
        large["parts"] = json!([{"id": "part-1", "quantity": 2}]);
        let (found, _) = nest(&library, &request(large)).unwrap();
        assert_eq!(on_stock(&found.layout, "full"), 2);
    }

    #[test]
    fn kept_parts_stay_and_the_first_sheet_is_next() {
        let library = svg(r#"<rect width="20" height="20"/>"#);
        let request = request(json!({
            "parts": [{"id": "part-1", "quantity": 9, "rotations": {"kind": "list", "degrees": [0]}}],
            "sheets": [{"id": "full", "width_mm": 50, "height_mm": 50},
                {"id": "leftover", "width_mm": 50, "height_mm": 30, "count": 1, "use_first": true}],
            "spacing_mm": 2, "edge_spacing_mm": 1
        }));
        let mut one = request.clone();
        one.parts[0].quantity = 1;
        one.sheets.pop();
        let keep = nest(&library, &one).unwrap().0.layout;
        let (found, report) = nest(&library, &with_keep(&request, &keep)).unwrap();
        assert!(report.validation.valid);
        assert_kept(&keep, &found.layout);
        assert_eq!(on_stock(&found.layout, "leftover"), 2);
        assert_eq!(found.layout.placements.len(), 9);
    }

    #[test]
    fn a_first_sheet_needs_a_count_and_no_anchor() {
        let (library, mut request) = squares(2, json!({"width_mm": 50, "height_mm": 50}));
        request.sheets.push(request.sheets[0].clone());
        request.sheets[1].use_first = true;
        let reason = |r: &Request| format!("{:#}", r.job(&library).unwrap_err());
        assert!(reason(&request).contains("sheet-type-2 is to be used first, so it needs a count"));
        request.sheets[1].count = Some(1);
        request.job(&library).unwrap();
        request.placement_anchor = PlacementAnchor::BottomLeft;
        assert!(reason(&request).contains("use_first cannot be combined with placement_anchor"));
    }
}
