//! "As many as fit": a fill_area job with one design on a one-sheet stock
//! climbs one copy at a time from the ordinary fill's first layout.
//! Only a stock of exactly one sheet takes it: with more sheets allowed the
//! ordinary fill spreads copies over them, which a one-sheet count cannot.
//! All phases share the caller's clock. Counts are only accepted after the
//! original fill job's independent check; failed trials preserve the incumbent.
use super::*;
use nestbolt_validator::{Footprint, job::usable_stock};

pub(super) fn eligible(job: &Job) -> bool {
    job.mode == Mode::FillArea
        && job.parts.len() == 1
        && job.stocks.len() == 1
        && job.stocks[0].count == Some(1)
        && job.stocks[0].outline.is_empty()
        && (job.stocks[0].defects.is_empty() || job.edge_clearance <= job.clearance)
}

fn count_bound(job: &Job) -> Result<u32> {
    let area =
        Footprint::from_polygons(&job.parts[0].geometry, job.units, RigidTransform::default())?
            .area();
    let usable = usable_stock(&job.stocks[0], job.units)?.map_or(0.0, |s| s.area());
    // Net area is a necessary condition only. Ignoring spacing makes the bound
    // loose, never a claim that this many copies can actually be placed. The
    // tolerance keeps an exact tiling's count from rounding down by one.
    Ok(((usable / area * (1.0 + 1e-9)).floor() as u32).min(job.parts[0].quantity))
}

/// The ordinary construction portfolio with an absolute, shared deadline,
/// including pass zero. A retry must not outlive the fill's remaining budget.
fn construct(
    job: &Job,
    seed: u64,
    clock: &Clock,
    until: f64,
    material: Option<&crate::scoring::MaterialAreas>,
) -> Result<Option<(Layout, Report)>> {
    let weight = (proxy_points(&job.parts[0]).len() as f64 / 16.0)
        .sqrt()
        .max(1.0);
    let charged = std::cell::Cell::new(0_u64);
    let mut probe = |used: u64| {
        clock.charge(
            Work::ConstructorCheck,
            used.saturating_sub(charged.get()) as f64 * weight,
        );
        charged.set(used);
        (clock.now() >= until).then_some(StopReason::Deadline)
    };
    let mut control = Control::with_used_probe(None, &mut probe);
    let result = crate::optimize::optimize_controlled_scored(
        job,
        crate::optimize::Options {
            construct: ConstructOptions {
                seed,
                ..Default::default()
            },
            passes: 1024,
        },
        &mut control,
        material,
        Fit::Scan,
        Some(clock),
        |_, _, _| {},
    );
    clock.charge(
        Work::ConstructorCheck,
        control.collision_checks().saturating_sub(charged.get()) as f64 * weight,
    );
    match result {
        Ok(warm) if warm.validation.valid && warm.best.complete => {
            Ok(Some((warm.best.layout, warm.validation)))
        }
        Ok(_) => Ok(None),
        Err(e) if e.is::<crate::control::Interrupted>() => Ok(None),
        Err(e) => Err(e),
    }
}

/// Add one copy on a second identical sheet at a known feasible transform.
fn next_start(incumbent: &Layout) -> Layout {
    let mut layout = incumbent.clone();
    for (index, p) in layout.placements.iter_mut().enumerate() {
        p.copy_index = index as u32;
    }
    let mut extra = layout.placements[0].clone();
    extra.copy_index = layout.placements.len() as u32;
    extra.sheet_id = format!("{}-extra", layout.sheets[0].id);
    layout.sheets.push(Sheet {
        id: extra.sheet_id.clone(),
        stock_id: layout.sheets[0].stock_id.clone(),
    });
    layout.placements.push(extra);
    layout
}

pub(super) fn optimize(
    job: &Job,
    options: Options,
    clock: &Clock,
    budget: f64,
    material: Option<&crate::scoring::MaterialAreas>,
    mut progress: impl FnMut(&Progress, &dyn Fn() -> Option<Layout>),
) -> Result<SheetResult> {
    let finish = match clock.timing() {
        Timing::Wall => (budget - 0.25).max(0.0),
        Timing::Work => budget,
    };
    // The ordinary fill's own warm start: pass 0 is stopped as it would be
    // without the switch (in work time only by the real limit; in wall time
    // not before `first_layout_seconds` or the deadline), and errors
    // read the same. Later passes stop after a tenth of what is left, which
    // the count search then uses, so the first fill can hold fewer copies than
    // the ordinary fill's full portfolio would; the climb is meant to win that
    // back, and the benchmark in the pull request checks it.
    let now = clock.now();
    let warm = warm_start_reporting(
        job,
        options.seed,
        clock,
        Until {
            first: finish.max(options.first_layout_seconds),
            incomplete: finish,
            complete: (now + (finish - now).max(0.0) * 0.1).min(finish),
        },
        options.seconds,
        material,
        Fit::Scan,
        &mut |layout, metrics| {
            report_first(clock, layout, metrics, &mut progress);
            None
        },
    )?;
    ensure!(
        warm.best.complete && warm.validation.valid,
        "could not place every part in {} s: allow more time, more sheets or fewer parts",
        options.seconds
    );
    let cut_short = warm.cut_short;
    let (layout, validation) = (warm.best.layout, warm.validation);
    let bound = count_bound(job)?;
    let warm_metrics = validation.metrics.clone().expect("checked fill");
    let mut result = SheetResult {
        algorithm: "nestbolt-fill-count-v1",
        seed: options.seed,
        seconds: options.seconds,
        warm_start: warm_metrics,
        unsupported: None,
        riders: 0,
        layout,
        validation,
        history: vec![],
        stats: Stats::default(),
        accepted_at_seconds: clock.elapsed(),
        elapsed_seconds: 0.0,
        work: 0.0,
        counts: Default::default(),
        repeatable: false,
        cut_short,
    };
    publish(&mut result, "fill-warm", clock, &mut progress);
    while !result.layout.placements.is_empty()
        && result.layout.placements.len() < bound as usize
        && clock.now() < finish
    {
        let q = result.layout.placements.len() as u32 + 1;
        let mut sub = job.clone();
        sub.mode = Mode::All;
        sub.parts[0].quantity = q;
        sub.stocks[0].count = None;
        // A shape the separation model cannot take keeps the construction and
        // says why, as the ordinary route does, rather than failing the nest.
        let model = match Model::new(&sub) {
            Ok(model) => model,
            Err(reason) => {
                result.unsupported = Some(reason.to_string());
                break;
            }
        };
        // One count: the incumbent plus a copy, then two fresh tries, the last
        // with all the time left. An error in a trial keeps the checked
        // incumbent, as a failed count does.
        let trial = (|| -> Result<bool> {
            for retry in 0..3u64 {
                let now = clock.now();
                if now >= finish {
                    break;
                }
                let until = now + (finish - now) * [0.25, 0.5, 1.0][retry as usize];
                let seed = options.seed.wrapping_add(retry);
                let start = if retry == 0 {
                    let layout = next_start(&result.layout);
                    let report = validate(&sub, &layout)?;
                    clock.validated(&sub, &layout);
                    Some((layout, report))
                } else {
                    construct(&sub, seed, clock, now + (until - now) * 0.1, None)?
                };
                let Some((layout, report)) = start else {
                    continue;
                };
                ensure!(report.valid, "invalid count-search warm start");
                let sheets = model.sheets_of(&layout)?;
                let mut search = Search {
                    model: &model,
                    rng: Xoshiro256PlusPlus::seed_from_u64(seed),
                    clock: clock.clone(),
                    best: (layout, report, clock.elapsed()),
                    history: vec![],
                    stats: Stats::default(),
                    progress: |_: &Progress, _: &dyn Fn() -> Option<Layout>| {},
                    check_cost: 0.0,
                    check_every: (until - now) * 0.1,
                };
                if search.metrics().sheets_used > 1 && clock.now() < until {
                    search.window_search(
                        sheets,
                        until,
                        options.compress_fraction,
                        options.window,
                    )?;
                }
                result.stats.direct_insertions += search.stats.direct_insertions;
                result.stats.separated_insertions += search.stats.separated_insertions;
                result.stats.failed_insertions += search.stats.failed_insertions;
                result.stats.ejections += search.stats.ejections;
                result.stats.ejection_moves += search.stats.ejection_moves;
                result.stats.eliminated_sheets += search.stats.eliminated_sheets;
                result.stats.compressions += search.stats.compressions;
                result.stats.rejected_layouts += search.stats.rejected_layouts;
                if search.metrics().sheets_used != 1 || search.best.0.placements.len() != q as usize
                {
                    continue;
                }
                let validation = validate(job, &search.best.0)?;
                clock.validated(job, &search.best.0);
                if validation.valid {
                    result.layout = search.best.0;
                    result.validation = validation;
                    result.accepted_at_seconds = clock.elapsed();
                    publish(&mut result, "fill-count", clock, &mut progress);
                    return Ok(true);
                }
                result.stats.rejected_layouts += 1;
            }
            Ok(false)
        })();
        match trial {
            Ok(true) => {}
            Ok(false) => break,
            Err(error) => {
                result.unsupported = Some(format!("the count search stopped: {error:#}"));
                break;
            }
        }
    }
    // Even the construction fallback is checked against the original cap and
    // stock limits, never against the relaxed all-parts sub-job.
    result.validation = validate(job, &result.layout)?;
    clock.validated(job, &result.layout);
    ensure!(result.validation.valid, "invalid final fill-count layout");
    let _ = clock.now(); // Account for a hard limit reached during the final check.
    Ok(result)
}

fn publish(
    result: &mut SheetResult,
    stage: &'static str,
    clock: &Clock,
    progress: &mut impl FnMut(&Progress, &dyn Fn() -> Option<Layout>),
) {
    let metrics = result.validation.metrics.as_ref().expect("checked fill");
    let p = Progress {
        elapsed_seconds: clock.elapsed(),
        stage,
        sheets: metrics.sheets_used,
        material: metrics.normalized_material,
    };
    progress(&p, &|| Some(result.layout.clone()));
    result.history.push(p);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job() -> Job {
        serde_json::from_value(json!({
            "version": 1, "name": "fill count", "units": "mm",
            "mode": "fill_area", "clearance": 1.0, "edge_clearance": 1.0,
            "parts": [{"id": "part", "quantity": 20, "priority": 1.0,
                "allow_mirror": false,
                "rotations": {"kind": "list", "degrees": [0, 90, 180, 270]},
                "geometry": [{"outer": [[0,0], [18,0], [18,5], [5,5], [5,12], [0,12]],
                    "holes": []}]}],
            "stocks": [{"id": "stock", "width": 55, "height": 36, "count": 1,
                "margins": {"left": 1, "right": 1, "bottom": 1, "top": 1},
                "outline": [], "defects": []}]
        }))
        .unwrap()
    }

    fn run(job: &Job, enabled: bool) -> SheetResult {
        optimize_with_areas_switched(
            job,
            Options {
                seconds: 4.0,
                timing: Timing::Work,
                time_limit: Some(60.0),
                ..Default::default()
            },
            true,
            None,
            None,
            enabled,
            |_, _| {},
        )
        .unwrap()
    }

    fn unchanged(job: &Job) {
        let a = run(job, false);
        let b = run(job, true);
        // Work-mode progress and reports, as well as the layout and work counts,
        // are identical. Only the measured elapsed wall seconds can differ.
        let stable = |r: SheetResult| {
            let mut value = serde_json::to_value(r).unwrap();
            value.as_object_mut().unwrap().remove("elapsed_seconds");
            value
        };
        assert_eq!(stable(a), stable(b));
    }

    #[test]
    fn fill_count_keeps_or_improves_construction_and_repeats() {
        let job = job();
        let off = run(&job, false);
        let on = run(&job, true);
        let again = run(&job, true);
        assert!(on.layout.placements.len() >= off.layout.placements.len());
        assert!(validate(&job, &on.layout).unwrap().valid);
        assert_eq!(on.validation.metrics.as_ref().unwrap().sheets_used, 1);
        assert_eq!(on.unsupported, None);
        assert!(on.repeatable && again.repeatable);
        assert_eq!(on.work, again.work);
        assert_eq!(
            serde_json::to_value(&on.layout).unwrap(),
            serde_json::to_value(&again.layout).unwrap()
        );
    }

    #[test]
    fn the_public_entry_point_takes_the_count_search_by_default() {
        let job = job();
        let options = Options {
            seconds: 4.0,
            timing: Timing::Work,
            time_limit: Some(60.0),
            ..Default::default()
        };
        let result = crate::sheets::optimize(&job, options, |_, _| {}).unwrap();
        assert_eq!(result.algorithm, "nestbolt-fill-count-v1");
        assert!(result.validation.valid && result.repeatable);
        // Everything else still takes the ordinary route.
        let mut more = job.clone();
        more.stocks[0].count = Some(2);
        let ordinary = crate::sheets::optimize(&more, options, |_, _| {}).unwrap();
        assert_ne!(ordinary.algorithm, "nestbolt-fill-count-v1");
    }

    #[test]
    fn only_a_one_sheet_stock_takes_the_count_search() {
        let mut job = job();
        job.parts[0].quantity = 2;
        let result = run(&job, true);
        assert_eq!(result.layout.placements.len(), 2);
        assert_eq!(result.validation.metrics.unwrap().sheets_used, 1);
        assert!(result.validation.valid);
        // With more sheets allowed, the ordinary fill spreads 20 copies over
        // two sheets; a one-sheet count would stop near 14.
        job.parts[0].quantity = 20;
        for count in [None, Some(3)] {
            job.stocks[0].count = count;
            assert!(!eligible(&job));
            unchanged(&job);
            assert_eq!(run(&job, true).layout.placements.len(), 20);
        }
    }

    #[test]
    fn other_jobs_keep_the_complete_legacy_result() {
        let mut mixed = job();
        let mut part = mixed.parts[0].clone();
        part.id = "other".into();
        mixed.parts.push(part);
        unchanged(&mixed);

        let mut polygon = job();
        polygon.stocks[0].outline = vec![nestbolt_validator::Polygon {
            outer: vec![[0.0, 0.0], [55.0, 0.0], [55.0, 30.0], [0.0, 36.0]],
            holes: vec![],
        }];
        unchanged(&polygon);

        let mut all = job();
        all.mode = Mode::All;
        all.parts[0].quantity = 2;
        unchanged(&all);

        let mut priority = job();
        priority.mode = Mode::FillPriority;
        unchanged(&priority);

        let mut zero_stock = job();
        zero_stock.stocks[0].count = Some(0);
        assert!(!eligible(&zero_stock));
        let errors: Vec<_> = [false, true]
            .into_iter()
            .map(|enabled| {
                optimize_with_areas_switched(
                    &zero_stock,
                    Options::default(),
                    true,
                    None,
                    None,
                    enabled,
                    |_, _| {},
                )
                .unwrap_err()
                .to_string()
            })
            .collect();
        assert_eq!(errors[0], errors[1]);
    }

    #[test]
    fn once_or_never_keeps_the_constructions_count() {
        for width in [40.0, 60.0] {
            let mut job = job();
            job.parts[0].geometry[0].outer =
                vec![[0.0, 0.0], [width, 0.0], [width, 30.0], [0.0, 30.0]];
            let off = run(&job, false);
            let on = run(&job, true);
            assert_eq!(on.layout.placements.len(), usize::from(width == 40.0));
            assert_eq!(on.layout.placements.len(), off.layout.placements.len());
            assert!(on.validation.valid);
            assert_eq!(on.unsupported, None);
        }
    }

    #[test]
    fn area_bound_subtracts_margins_and_overlapping_defects_once() {
        let mut job = job();
        job.parts[0].quantity = 100;
        job.parts[0].geometry[0].outer = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        assert_eq!(count_bound(&job).unwrap(), 18); // 53 * 34 / 100
        let defect = nestbolt_validator::Polygon {
            outer: vec![[1.0, 1.0], [21.0, 1.0], [21.0, 11.0], [1.0, 11.0]],
            holes: vec![],
        };
        job.stocks[0].defects = vec![defect.clone(), defect];
        assert_eq!(count_bound(&job).unwrap(), 16);
        assert!(eligible(&job));
        let on = run(&job, true);
        assert!(on.validation.valid);
        assert_eq!(on.unsupported, None);
        job.edge_clearance = 2.0;
        assert!(!eligible(&job));
        unchanged(&job);
    }

    #[test]
    fn construction_and_trials_share_a_work_deadline() {
        let job = job();
        let clock = Clock::new(Timing::Work, 60.0);
        clock.charge(Work::ConstructorCheck, CHECKS_PER_SECOND);
        assert!(construct(&job, 0, &clock, 0.5, None).unwrap().is_none());
        assert_eq!(clock.work(), 1.0);
    }

    #[test]
    fn a_work_budget_too_short_for_the_first_fill_still_gets_it() {
        // The ordinary fill never stops its first construction pass for the
        // work budget, only for the real limit; neither may the count search.
        let job = job();
        let tiny = |enabled| {
            optimize_with_areas_switched(
                &job,
                Options {
                    seconds: 0.001,
                    timing: Timing::Work,
                    time_limit: Some(60.0),
                    ..Default::default()
                },
                true,
                None,
                None,
                enabled,
                |_, _| {},
            )
            .unwrap()
        };
        let (off, on) = (tiny(false), tiny(true));
        assert!(!off.layout.placements.is_empty());
        assert!(on.layout.placements.len() >= off.layout.placements.len());
        assert!(on.validation.valid);
    }
}
