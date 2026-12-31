//! Deterministic repacking search over the shared prepared geometry. This is the
//! first improvement stage; fixed passes are explicit experimental work budgets.
use std::cmp::Ordering;
use std::collections::HashMap;

use anyhow::{Result, ensure};
use nestbolt_validator::job::{Job, Metrics, Mode, Report, validate};
use serde::Serialize;

use crate::construct::{
    Construction, Options as ConstructOptions, PreparedJob, Refinement, Rejected,
};
use crate::control::{Control, Interrupted, StopReason};

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub construct: ConstructOptions,
    /// Includes the initial construction. Every requested pass is accounted for.
    /// Six or more passes also enable up to fifteen bounded finishing trials per
    /// 64-pass block (and at the requested final pass), recorded in `polishing`
    /// and sharing the same collision/deadline control. After the first block,
    /// legacy and diversified constructions share each successive search seed.
    pub passes: u32,
}

#[derive(Debug, Serialize)]
pub struct Progress {
    pub pass: u32,
    pub stage: &'static str,
    pub contact_search: bool,
    pub interleaved_copies: bool,
    pub seed: u64,
    pub sheet_limit: Option<usize>,
    pub complete: bool,
    pub accepted: bool,
    pub sheets: usize,
    pub material: Option<f64>,
    pub placed_area: Option<f64>,
    pub placed_priority: Option<f64>,
    pub collision_checks: u64,
}

#[derive(Debug, Serialize)]
pub struct SearchResult {
    pub algorithm: &'static str,
    pub seed: u64,
    pub requested_passes: u32,
    pub completed_passes: u32,
    pub best: Construction,
    pub validation: Report,
    pub history: Vec<Progress>,
    /// Bounded finishing trials, separate from the requested repacking passes.
    pub polishing: Vec<Progress>,
    pub collision_checks: u64,
    pub stopped: Option<StopReason>,
}

fn seed(base: u64, pass: u32) -> u64 {
    base.wrapping_add(u64::from(pass).wrapping_mul(0x9e3779b97f4a7c15))
}

fn shuffled_order(count: usize, mut state: u64) -> Vec<usize> {
    let mut order: Vec<_> = (0..count).collect();
    for i in (1..count).rev() {
        state = state.wrapping_add(0x9e3779b97f4a7c15);
        let mut bits = state;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d049bb133111eb);
        bits ^= bits >> 31;
        order.swap(i, (bits % (i as u64 + 1)) as usize);
    }
    order
}

/// The initial construction. A [`Rejected`] one retries with derived seeds, so
/// a collision the engine missed never ends the search before it has a layout.
fn initial_construction(
    prepared: &PreparedJob<'_>,
    construct: ConstructOptions,
    control: &mut Control<'_>,
) -> Result<Construction> {
    let mut attempt = 0;
    loop {
        let options = ConstructOptions {
            seed: if attempt == 0 {
                construct.seed
            } else {
                seed(construct.seed ^ 0x5851f42d4c957f2d, attempt)
            },
            ..construct
        };
        match prepared.construct_ordered(options, None, None, Refinement::None, control) {
            Err(error) if error.is::<Rejected>() && attempt < 7 => attempt += 1,
            other => return other,
        }
    }
}

pub(crate) fn better(candidate: &Metrics, incumbent: &Metrics, mode: Mode) -> bool {
    match mode {
        Mode::All => {
            candidate.sheets_used < incumbent.sheets_used
                || (candidate.sheets_used == incumbent.sheets_used
                    && candidate.material_area < incumbent.material_area)
        }
        Mode::FillArea => {
            candidate.placed_area > incumbent.placed_area
                || (candidate.placed_area == incumbent.placed_area
                    && candidate.material_area < incumbent.material_area)
        }
        // One more copy of a higher priority is worth more than any number of
        // lower ones, so a crowd of small fillers never displaces it.
        Mode::FillPriority => {
            let placed = |metrics: &Metrics| -> Vec<u32> {
                let levels = metrics.placed_by_priority.iter();
                levels.map(|level| level.placed).collect()
            };
            match placed(candidate).cmp(&placed(incumbent)) {
                Ordering::Equal => better(candidate, incumbent, Mode::FillArea),
                other => other == Ordering::Greater,
            }
        }
    }
}

/// Run every declared pass and retain the independently valid incumbent. Failed
/// attempts remain in history; a sheet-removal attempt never relaxes stock caps.
/// At six or more passes, compression first tries three progressively smaller
/// reductions of the last-sheet height. Up to twelve further attempts repeat
/// successful reductions, decreasing the step after failure. No repacking pass
/// is replaced. Finishing runs every 64 passes and at the requested last pass,
/// sharing the same control as the main search. Runs through 64 passes preserve
/// the earlier schedule; longer runs retain its checked incumbent.
/// This fixed-pass API has no time-budget promise. Use `optimize_controlled` for
/// a deterministic collision limit or cooperative cancellation/deadline hook.
pub fn optimize(
    job: &Job,
    options: Options,
    progress: impl FnMut(&Progress),
) -> Result<SearchResult> {
    optimize_controlled(job, options, &mut Control::unlimited(), progress)
}

/// Interrupt a search at cooperative checkpoints and retain only its last
/// independently checked incumbent. While no layout is complete, that is the
/// checked trial with the most parts. If interrupted before the initial layout,
/// return a typed `Interrupted` error; no partially constructed layout escapes.
/// Geometry operations and independent validation finish before yielding.
pub fn optimize_controlled(
    job: &Job,
    options: Options,
    control: &mut Control<'_>,
    progress: impl FnMut(&Progress),
) -> Result<SearchResult> {
    let mut progress = progress;
    let progress = |p: &Progress, _: &Construction, _: &Report| progress(p);
    optimize_controlled_scored(job, options, control, None, None, Fit::Scan, None, progress)
}

/// What a search does with free parts that fit no stock region at a grid angle,
/// and with parts that fit none at any allowed angle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fit {
    /// Construct free parts also at the scanned angles where they fit.
    Scan,
    /// Scan, and fail with [`crate::construct::Unfit`] before the first pass
    /// when a part fits no stock region, for callers that need every part.
    Require,
    /// Keep the grid, for single-size sub-jobs: a part that fits another size
    /// at a grid angle must not get the scan on this one.
    Grid,
}

/// `progress` also gets the incumbent as it stands after the entry, with its check.
/// `held` is how many copies one copy of a part counts for, by part id, when small
/// parts lie in the holes of others.
#[allow(clippy::too_many_arguments)]
pub(crate) fn optimize_controlled_scored(
    job: &Job,
    options: Options,
    control: &mut Control<'_>,
    material: Option<&crate::scoring::MaterialAreas>,
    held: Option<&HashMap<String, usize>>,
    fit: Fit,
    clock: Option<&crate::clock::Clock>,
    mut progress: impl FnMut(&Progress, &Construction, &Report),
) -> Result<SearchResult> {
    ensure!(
        (1..=1024).contains(&options.passes),
        "search needs 1..=1024 passes"
    );
    let debug_started = std::env::var_os("NESTBOLT_DEBUG").map(|_| jagua_rs::Instant::now());
    let mut prepared = PreparedJob::new_controlled_scored(job, material, control)?;
    match fit {
        Fit::Scan => {}
        Fit::Require => prepared.ensure_parts_fit_controlled(options.construct, control)?,
        Fit::Grid => prepared.grid_only(),
    }
    let check_layout = |layout: &nestbolt_validator::job::Layout| -> Result<Report> {
        let mut report = validate(job, layout)?;
        if let Some(clock) = clock {
            clock.validated(job, layout);
        }
        if let Some(material) = material {
            material.apply(layout, &mut report)?;
        }
        Ok(report)
    };
    if let Some(started) = debug_started {
        eprintln!(
            "debug warm prepared: {:.2} s",
            started.elapsed().as_secs_f64()
        );
    }
    let mut best = initial_construction(&prepared, options.construct, control)?;
    if let Some(started) = debug_started {
        eprintln!(
            "debug warm constructed: {:.2} s",
            started.elapsed().as_secs_f64()
        );
    }
    let mut validation = check_layout(&best.layout)?;
    if let Some(started) = debug_started {
        eprintln!(
            "debug warm validated: {:.2} s",
            started.elapsed().as_secs_f64()
        );
    }
    let mut history = vec![];
    // Preserve the complete original 64-pass portfolio and its finishing trials.
    // Longer runs continue from that checked incumbent in further 64-pass blocks.
    let mut polishing = vec![];
    let mut finish = |best: &mut Construction,
                      validation: &mut Report,
                      pass_end: u32,
                      control: &mut Control<'_>,
                      progress: &mut dyn FnMut(&Progress, &Construction, &Report)|
     -> Result<()> {
        if validation.valid && !best.layout.sheets.is_empty() {
            let first_trial = polishing.len();
            let fractions = [0.03, 0.01, 0.003];
            let mut repeated_fraction = 0;
            for step in 0..15 {
                // Failed initial trials give no evidence of compressible space.
                // Avoid repeating the expensive restore/validation work in that case.
                if step == 3
                    && !polishing[first_trial..]
                        .iter()
                        .any(|p: &Progress| p.accepted)
                {
                    break;
                }
                if control.checkpoint().is_err() {
                    break;
                }
                // Preserve the first three trials and their random streams exactly.
                // Continuing from that incumbent cannot undo their accepted gains.
                let fraction = fractions[if step < 3 { step } else { repeated_fraction }];
                let pass = pass_end + step as u32;
                let trial_seed = seed(options.construct.seed, pass);
                let before = control.collision_checks();
                let candidate =
                    match prepared.compress_last_sheet(&best.layout, fraction, trial_seed, control)
                    {
                        Err(error) if error.is::<Interrupted>() => break,
                        Err(error) if error.is::<Rejected>() => None,
                        other => other?,
                    };
                let checked = candidate
                    .as_ref()
                    .map(|c| check_layout(&c.layout))
                    .transpose()?;
                let metrics = checked.as_ref().and_then(|c| c.metrics.as_ref());
                let accepted = checked.as_ref().is_some_and(|r| r.valid)
                    && metrics
                        .is_some_and(|m| better(m, validation.metrics.as_ref().unwrap(), job.mode));
                let entry = Progress {
                    pass,
                    stage: "compress-last-sheet",
                    contact_search: false,
                    interleaved_copies: false,
                    seed: trial_seed,
                    sheet_limit: None,
                    complete: candidate.is_some(),
                    accepted,
                    sheets: candidate
                        .as_ref()
                        .map_or(best.layout.sheets.len(), |c| c.layout.sheets.len()),
                    material: metrics.map(|m| m.normalized_material),
                    placed_area: metrics.map(|m| m.placed_area),
                    placed_priority: metrics.map(|m| m.placed_priority),
                    collision_checks: control.collision_checks() - before,
                };
                if accepted {
                    *best = candidate.unwrap();
                    *validation = checked.unwrap();
                }
                progress(&entry, best, validation);
                polishing.push(entry);
                if step >= 3 && !accepted {
                    repeated_fraction += 1;
                    if repeated_fraction == fractions.len() {
                        break;
                    }
                }
            }
        }
        Ok(())
    };
    // The trial with the most parts while none is complete. It stays apart until
    // the search ends, so that it changes no pass.
    let mut fullest: Option<(Construction, Report)> = None;
    let copies = |trial: &Construction| -> usize {
        let placed = trial.layout.placements.iter();
        held.map_or(placed.len(), |held| placed.map(|p| held[&p.part_id]).sum())
    };
    for pass in 0..options.passes {
        // Pass zero records the completed initial construction. After that,
        // interruption leaves its complete, validated incumbent untouched.
        if pass > 0 && control.checkpoint().is_err() {
            break;
        }
        // Compare refinement to the initial constructor before changing its
        // ordering or random stream. Later passes explore new orders and caps.
        let portfolio_pass = if pass < 64 {
            pass
        } else {
            64 + (pass - 64) / 2
        };
        let diversified = pass >= 64 && pass % 2 == 1;
        let trial_seed = seed(
            options.construct.seed,
            if pass <= 2 { 0 } else { portfolio_pass },
        );
        let sheet_limit = if portfolio_pass >= 3
            && portfolio_pass % 3 == 0
            && job.mode == Mode::All
            && validation.valid
            && best.layout.sheets.len() > 1
        {
            Some(best.layout.sheets.len() - 1)
        } else {
            None
        };
        let repairing = !diversified && sheet_limit.is_some() && portfolio_pass % 6 == 3;
        let refinement = if pass == 0 {
            Refinement::None
        } else if diversified {
            Refinement::Diversified {
                right: portfolio_pass % 4 < 2,
            }
        } else if repairing || portfolio_pass % 2 == 0 {
            Refinement::Contacts
        } else {
            Refinement::Translation
        };
        let interleaved_copies = !repairing && portfolio_pass >= 3 && portfolio_pass % 4 >= 2;
        let attempted = if pass == 0 {
            Ok(None)
        } else if repairing {
            prepared
                .repair_ranked(
                    &best.layout,
                    (portfolio_pass / 6) as usize,
                    ConstructOptions {
                        seed: trial_seed,
                        ..options.construct
                    },
                    control,
                )
                .map(Some)
        } else {
            let grouped: Vec<_> = shuffled_order(job.parts.len(), trial_seed)
                .into_iter()
                .flat_map(|index| (0..job.parts[index].quantity).map(move |copy| (index, copy)))
                .collect();
            let mut order: Vec<_> = if interleaved_copies {
                shuffled_order(grouped.len(), trial_seed ^ 0xd1b54a32d192ed03)
                    .into_iter()
                    .map(|index| grouped[index])
                    .collect()
            } else {
                grouped
            };
            // Shuffled within each priority: a trial that places fillers first
            // has no room for the rest and is only thrown away.
            if job.mode == Mode::FillPriority {
                let priority = |copy: &(usize, u32)| job.parts[copy.0].priority;
                order.sort_by(|a, b| priority(b).total_cmp(&priority(a)));
            }
            prepared
                .construct_ordered(
                    ConstructOptions {
                        seed: trial_seed,
                        ..options.construct
                    },
                    if pass <= 2 { None } else { Some(&order) },
                    sheet_limit,
                    refinement,
                    control,
                )
                .map(Some)
        };
        let mut rejected = false;
        let mut candidate = match attempted {
            Err(error) if error.is::<Interrupted>() => break,
            Err(error) if error.is::<Rejected>() => {
                rejected = true;
                None
            }
            other => other?,
        };
        let checked = if let Some(ref c) = candidate {
            Some(check_layout(&c.layout)?)
        } else {
            None
        };
        let report = checked.as_ref().unwrap_or(&validation);
        let current = candidate.as_ref().unwrap_or(&best);
        let accepted = report.valid
            && (pass == 0
                || !validation.valid
                || better(
                    report.metrics.as_ref().expect("valid metrics"),
                    validation
                        .metrics
                        .as_ref()
                        .expect("valid incumbent metrics"),
                    job.mode,
                ));
        let metrics = report.metrics.as_ref();
        let entry = Progress {
            pass,
            stage: if pass == 0 {
                "construct"
            } else if rejected {
                "rejected"
            } else if pass == 1 {
                "refine"
            } else if pass == 2 {
                "contacts"
            } else if repairing {
                "repair-sheet"
            } else if sheet_limit.is_some() {
                "remove-sheet"
            } else {
                "repack"
            },
            contact_search: matches!(
                refinement,
                Refinement::Contacts | Refinement::Diversified { .. }
            ),
            interleaved_copies,
            seed: trial_seed,
            sheet_limit,
            complete: current.complete && !rejected,
            accepted,
            sheets: current.layout.sheets.len(),
            material: metrics.filter(|_| !rejected).map(|m| m.normalized_material),
            placed_area: metrics.filter(|_| !rejected).map(|m| m.placed_area),
            placed_priority: metrics.filter(|_| !rejected).map(|m| m.placed_priority),
            collision_checks: current.collision_checks,
        };
        if pass > 0 && accepted {
            best = candidate.take().expect("later pass has candidate");
            validation = checked.expect("candidate checked");
        } else if !validation.valid
            && let (Some(trial), Some(check)) = (candidate, checked)
            && check.violations.iter().all(|v| v.code == "quantity")
            && copies(&trial) > copies(fullest.as_ref().map_or(&best, |(trial, _)| trial))
        {
            fullest = Some((trial, check));
        }
        progress(&entry, &best, &validation);
        history.push(entry);
        if options.passes >= 6 && ((pass + 1) % 64 == 0 || pass + 1 == options.passes) {
            finish(&mut best, &mut validation, pass + 1, control, &mut progress)?;
        }
    }
    if !validation.valid
        && let Some(trial) = fullest
    {
        (best, validation) = trial;
    }
    Ok(SearchResult {
        algorithm: "nestbolt-repack-v18",
        seed: options.construct.seed,
        requested_passes: options.passes,
        completed_passes: history.len() as u32,
        best,
        validation,
        history,
        polishing,
        collision_checks: control.collision_checks(),
        stopped: control.stop_reason(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nestbolt_validator::job::{
        Layout, Margins, Part, Placement, Rotations, Sheet, Stock, rectangle,
    };
    use nestbolt_validator::{RigidTransform, Units};

    #[test]
    fn one_copy_of_a_higher_priority_outweighs_any_number_of_lower_ones() {
        let square = |id: &str, side: f64, quantity, priority| Part {
            id: id.into(),
            quantity,
            geometry: vec![rectangle(0.0, 0.0, side, side)],
            rotations: Rotations::List { degrees: vec![0.0] },
            allow_mirror: false,
            priority,
        };
        let job = Job {
            version: 1,
            name: "levels".into(),
            units: Units::Mm,
            clearance: 0.0,
            edge_clearance: 0.0,
            mode: Mode::FillPriority,
            parts: vec![square("filler", 2.0, 9, 1.0), square("needed", 1.0, 2, 5.0)],
            stocks: vec![Stock {
                id: "sheet".into(),
                width: 40.0,
                height: 10.0,
                count: Some(1),
                margins: Margins::default(),
                outline: vec![],
                defects: vec![],
            }],
        };
        // The copies stand in a row, `gap` apart.
        let metrics = |needed: u32, filler: u32, gap: f64| {
            let copies = (0..needed).map(|n| ("needed", n));
            let copies = copies.chain((0..filler).map(|n| ("filler", n)));
            let placements = copies.enumerate().map(|(i, (id, copy_index))| Placement {
                part_id: id.into(),
                copy_index,
                sheet_id: "s".into(),
                transform: RigidTransform {
                    translation: [i as f64 * 3.0, i as f64 * gap],
                    rotation_radians: 0.0,
                    mirrored: false,
                },
            });
            let layout = Layout {
                version: 1,
                units: Units::Mm,
                sheets: vec![Sheet {
                    id: "s".into(),
                    stock_id: "sheet".into(),
                }],
                placements: placements.collect(),
            };
            validate(&job, &layout).unwrap().metrics.unwrap()
        };
        let beats = |a: &Metrics, b: &Metrics| {
            assert!(!(better(a, b, job.mode) && better(b, a, job.mode)));
            better(a, b, job.mode)
        };
        // Nine fillers add up to 9, more area and a higher sum than one needed part's 5.
        assert!(beats(&metrics(1, 0, 0.0), &metrics(0, 9, 0.0)));
        assert!(beats(&metrics(2, 0, 0.0), &metrics(1, 9, 0.0)));
        // The same at the top: the next priority decides, then the material.
        assert!(beats(&metrics(1, 3, 0.0), &metrics(1, 2, 0.0)));
        assert!(beats(&metrics(1, 2, 0.0), &metrics(1, 2, 0.5)));
        assert!(!beats(&metrics(1, 2, 0.0), &metrics(1, 2, 0.0)));
    }

    #[test]
    fn a_part_that_holds_others_counts_for_all_of_them() {
        // Room for a few of the small squares or one of the large ones.
        let part = |id: &str, side: f64, quantity| Part {
            id: id.into(),
            quantity,
            geometry: vec![rectangle(0.0, 0.0, side, side)],
            rotations: Rotations::List { degrees: vec![0.0] },
            allow_mirror: false,
            priority: 1.0,
        };
        let job = Job {
            version: 1,
            name: "held".into(),
            units: Units::Mm,
            clearance: 0.2,
            edge_clearance: 0.2,
            mode: Mode::All,
            parts: vec![part("small", 5.0, 9), part("host", 11.0, 2)],
            stocks: vec![Stock {
                id: "sheet".into(),
                width: 17.0,
                height: 17.0,
                count: Some(1),
                margins: Margins::default(),
                outline: vec![],
                defects: vec![],
            }],
        };
        let hosts = |held: Option<usize>| {
            let held = held.map(|n| HashMap::from([("small".into(), 1), ("host".into(), n)]));
            let construct = ConstructOptions::default();
            let options = Options {
                construct,
                passes: 32,
            };
            let mut control = Control::unlimited();
            let (fit, quiet) = (Fit::Scan, |_: &Progress, _: &Construction, _: &Report| {});
            let held = held.as_ref();
            let found = optimize_controlled_scored(
                &job,
                options,
                &mut control,
                None,
                held,
                fit,
                None,
                quiet,
            );
            let layout = found.unwrap().best.layout;
            assert!(layout.placements.len() < 11);
            let placed = layout.placements.iter();
            placed.filter(|p| p.part_id == "host").count()
        };
        assert_eq!(hosts(None), 0);
        assert_eq!(hosts(Some(20)), 1);
    }
}
