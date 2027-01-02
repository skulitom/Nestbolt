//! Says what to change when a search fails, with the sizes and areas that
//! decide it. Keep fit errors for parts that really do not fit.
use crate::construct::Unfit;
use nestbolt_validator::{
    Units,
    job::{Job, Mode, Part, Stock},
};

/// Largest usable width and height of a stock, inside its margins.
fn usable(stock: &Stock) -> [f64; 2] {
    let m = &stock.margins;
    [
        (stock.width - m.left - m.right).max(0.0),
        (stock.height - m.bottom - m.top).max(0.0),
    ]
}

fn area([w, h]: [f64; 2]) -> f64 {
    w * h
}

/// Keep the validator's precision on a close fit. Rounding everything to
/// tenths can show a rejected part and the usable sheet as the same size.
fn dimension(length: f64) -> String {
    let value = (length * 1e6).round() / 1e6;
    if value.fract() == 0.0 {
        format!("{value:.1}")
    } else {
        value.to_string()
    }
}

/// The least area a copy covers. Components of a LightBurn unit may lie on each
/// other, so only the largest one is certain.
fn least_area(part: &Part) -> f64 {
    part.geometry
        .iter()
        .map(crate::curves::polygon_area)
        .fold(0.0, f64::max)
}

fn largest(job: &Job) -> Option<[f64; 2]> {
    job.stocks
        .iter()
        .filter(|s| s.count != Some(0))
        .map(usable)
        .max_by(|a, b| area(*a).total_cmp(&area(*b)))
        .filter(|s| area(*s) > 0.0)
}

fn unit(job: &Job) -> &'static str {
    match job.units {
        Units::Mm => " mm",
        Units::Inch => " in",
        Units::Unitless => "",
    }
}

/// Use the original part and stock, after the search has mapped any filled
/// host back to its own id. Polygon jobs can be in inches or unitless.
fn sizes(job: &Job, unfit: &Unfit) -> Option<String> {
    let part = job.parts.iter().find(|p| p.id == unfit.part)?;
    let largest = largest(job)?;
    let unit = unit(job);
    let points: Vec<_> = part
        .geometry
        .iter()
        .flat_map(|g| g.outer.iter().copied())
        .collect();
    let b = crate::curves::bounds(&points);
    let edge = job.edge_clearance;
    let allowance = if edge > 0.0 {
        format!(
            ". With {}{unit} reserved at each edge, at most {} × {}{unit} remain on that sheet",
            dimension(edge),
            dimension((largest[0] - 2.0 * edge).max(0.0)),
            dimension((largest[1] - 2.0 * edge).max(0.0))
        )
    } else {
        String::new()
    };
    Some(format!(
        "{} is {} × {}{unit}; the largest sheet has {} × {}{unit} inside its margins{allowance}",
        part.id,
        dimension(b[2] - b[0]),
        dimension(b[3] - b[1]),
        dimension(largest[0]),
        dimension(largest[1])
    ))
}

/// Compare a lower bound on the parts' area with an upper bound
/// on usable stock. Allow for roundoff before raising the minimum
/// sheet count. An unlimited size rules out this diagnosis.
fn area_shortage(job: &Job) -> Option<anyhow::Error> {
    if job.mode != Mode::All {
        return None;
    }
    let largest = area(largest(job)?);
    let (given, sheets) = job.stocks.iter().try_fold((0.0, 0_u64), |(sum, n), s| {
        s.count
            .map(|c| (sum + f64::from(c) * area(usable(s)), n + u64::from(c)))
    })?;
    let needed: f64 = job
        .parts
        .iter()
        .map(|p| f64::from(p.quantity) * least_area(p))
        .sum();
    let lower = needed * (1.0 - 1e-9);
    if lower - given <= 1e-6 {
        return None;
    }
    let unit = match job.units {
        Units::Mm => "mm²",
        Units::Inch => "in²",
        Units::Unitless => "square units",
    };
    let minimum = (lower / largest).ceil();
    let plural = if sheets == 1 { "" } else { "s" };
    Some(anyhow::anyhow!(
        "insufficient stock. The parts need at least {} {unit}. With {sheets} sheet{plural}, \
         at most {} {unit} is available inside the margins, so more time will not help. \
         At least {minimum:.0} sheets of the largest size are needed. Add sheets or request fewer parts",
        dimension(needed),
        dimension(given)
    ))
}

/// Collision outlines can reject a part that fits the exact frame.
/// Only replace that error when every part has a permitted orientation
/// inside the same stock's margins and edge clearance. `searched` is the job
/// with the room for the leads, when there are any: more sheets do not help a
/// part that fits only without its lead.
fn fit_shortage(job: &Job, searched: &Job) -> Option<anyhow::Error> {
    let shortage = area_shortage(job)?;
    crate::rects::each_fits(searched).then_some(shortage)
}

/// Width and height that a part takes up with its leads, rounded up. Only when
/// the leads decide: the part itself must fit one of the sheets.
fn size_with_leads(job: &Job, with_leads: &Job, unfit: &Unfit) -> Option<String> {
    let drawn = job.parts.iter().find(|p| p.id == unfit.part)?;
    let fits = |stock: &&Stock| {
        crate::rects::each_fits(&Job {
            parts: vec![Part {
                quantity: 1,
                ..drawn.clone()
            }],
            stocks: vec![(*stock).clone()],
            mode: Mode::All,
            ..job.clone()
        })
    };
    job.stocks
        .iter()
        .filter(|s| s.count != Some(0))
        .find(fits)?;
    let part = with_leads.parts.iter().find(|p| p.id == unfit.part)?;
    let points: Vec<_> = part
        .geometry
        .iter()
        .flat_map(|g| g.outer.iter().copied())
        .collect();
    let b = crate::curves::bounds(&points);
    let up = |length: f64| dimension((length * 1e3).ceil() / 1e3);
    Some(format!(
        ". With its leads the part takes up {} × {}{}; shorter leads or none need less",
        up(b[2] - b[0]),
        up(b[3] - b[1]),
        unit(job)
    ))
}

/// Keep the typed fit error and its short Display text for Rust callers.
/// The CLI, JS and integrators printing the full chain get the sizes too.
pub(crate) fn sheet_failure(job: &Job, error: anyhow::Error) -> anyhow::Error {
    // Only enrich a bare Unfit. Never discard an existing cause or context.
    if error.chain().len() != 1 {
        return error;
    }
    let unfit = match error.downcast::<Unfit>() {
        Ok(unfit) => unfit,
        Err(other) => return other,
    };
    if let Some(reason) = fit_shortage(job, job) {
        return reason;
    }
    match sizes(job, &unfit) {
        Some(detail) => anyhow::anyhow!(detail).context(unfit),
        None => unfit.into(),
    }
}

/// Project requests and their areas are always in millimetres.
/// `with_leads` is the job that was searched, when it holds room for leads.
pub(crate) fn failure(job: &Job, with_leads: Option<&Job>, error: anyhow::Error) -> anyhow::Error {
    if let Some(unfit) = error.downcast_ref::<Unfit>() {
        if let Some(reason) = fit_shortage(job, with_leads.unwrap_or(job)) {
            return reason;
        }
        return match sizes(job, unfit) {
            Some(detail) => {
                let leads = with_leads
                    .and_then(|searched| size_with_leads(job, searched, unfit))
                    .unwrap_or_default();
                anyhow::anyhow!("{error:#}. {detail}{leads}")
            }
            None => error,
        };
    }
    if let Some(reason) = area_shortage(job) {
        return reason;
    }
    if let Some(incomplete) = error.downcast_ref::<crate::sheets::Incomplete>()
        && !incomplete.placed.is_empty()
    {
        let placed = incomplete.placed.len();
        let total: u32 = job.parts.iter().map(|p| p.quantity).sum();
        // One size with a count: how many sheets the same density would take.
        let rate = match &job.stocks[..] {
            [Stock { count: Some(n), .. }] => {
                let sheets = (f64::from(total) * f64::from(*n) / placed as f64).ceil();
                format!("; at that rate all of them take about {sheets} sheets")
            }
            _ => String::new(),
        };
        return anyhow::anyhow!(
            "{error:#}. The best layout found holds {placed} of {total} parts{rate}"
        );
    }
    error
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn too_few_sheets_do_not_make_the_panel_oversize() {
        let mut job: Job =
            serde_json::from_str(include_str!("../../../examples/taper-job.json")).unwrap();
        job.stocks[0].count = Some(2);
        for (units, suffix) in [
            (Units::Mm, "mm²"),
            (Units::Inch, "in²"),
            (Units::Unitless, "square units"),
        ] {
            job.units = units;
            let error = crate::sheets::optimize(&job, Default::default(), |_, _| {
                panic!("impossible preview")
            })
            .unwrap_err();
            let msg = error.to_string();
            assert!(
                msg.contains("insufficient stock")
                    && msg.contains(&format!("110200.0 {suffix}"))
                    && msg.contains("more time will not help")
                    && msg.contains("At least 3 sheets"),
                "{msg}"
            );
            assert!(!error.is::<Unfit>());
            let panel = Unfit {
                part: "panel".into(),
            };
            assert_eq!(failure(&job, None, panel.into()).to_string(), msg);
        }
        job.stocks[0].count = Some(3);
        assert!(fit_shortage(&job, &job).is_none());
        job.stocks[0].count = Some(2);
        job.parts[0].geometry = vec![nestbolt_validator::job::rectangle(0.0, 0.0, 189.991, 230.0)];
        let error =
            crate::sheets::optimize(&job, Default::default(), |_, _| panic!("invalid preview"))
                .unwrap_err();
        assert_eq!(error.downcast_ref::<Unfit>().unwrap().part, "panel");
    }

    #[test]
    fn a_plate_that_fits_only_without_its_lead_is_named_and_no_sheets_are_asked_for() {
        let mut job: Job =
            serde_json::from_str(include_str!("../../../examples/taper-job.json")).unwrap();
        job.stocks[0].count = Some(2);
        let unfit = || crate::construct::Unfit {
            part: job.parts[0].id.clone(),
        };
        let usable = usable(&job.stocks[0]);
        let with_lead = |over: f64| {
            let mut searched = job.clone();
            searched.parts[0].geometry = vec![nestbolt_validator::job::rectangle(
                0.0,
                0.0,
                usable[0] - 1.0 + over,
                usable[1] - 1.0,
            )];
            searched
        };
        // The lead fits too: the sheets are what is short.
        let message = failure(&job, Some(&with_lead(0.0)), unfit().into()).to_string();
        assert!(message.contains("Add sheets"), "{message}");
        // It does not: no number of sheets helps.
        let message = failure(&job, Some(&with_lead(1.1234)), unfit().into()).to_string();
        assert!(!message.contains("sheets of the largest size"), "{message}");
        assert!(
            message.contains("does not fit any sheet")
                && message.contains("With its leads the part takes up")
                && message.contains(&dimension(usable[0] + 0.124)),
            "{message}"
        );
        // Too large by itself: nothing about leads, they are not the reason.
        let mut larger = job.clone();
        larger.parts[0].geometry = with_lead(2.0).parts.remove(0).geometry;
        let message = failure(&larger, Some(&with_lead(5.0)), unfit().into()).to_string();
        assert!(
            message.contains("does not fit any sheet") && !message.contains("leads"),
            "{message}"
        );
    }

    #[test]
    fn area_does_not_override_rotation_permissions_or_partial_orders() {
        let mut job: Job =
            serde_json::from_str(include_str!("../../../examples/taper-job.json")).unwrap();
        assert!(area_shortage(&job).is_none());
        job.stocks[0].count = Some(2);
        job.mode = Mode::FillArea;
        assert!(area_shortage(&job).is_none());
        job.mode = Mode::All;
        job.parts[0].rotations = nestbolt_validator::job::Rotations::List {
            degrees: vec![90.0],
        };
        assert!(area_shortage(&job).is_some());
        let panel = Unfit {
            part: "panel".into(),
        };
        let error = sheet_failure(&job, panel.into());
        assert!(error.is::<Unfit>());
    }

    #[test]
    fn a_near_miss_shows_the_actual_width_and_the_allowance_at_both_edges() {
        let mut job: Job =
            serde_json::from_str(include_str!("../../../examples/edge-fit-job.json")).unwrap();
        job.parts[0].geometry = vec![nestbolt_validator::job::rectangle(
            0.0, 0.0, 1479.991, 1720.0,
        )];
        let error = crate::construct::Unfit {
            part: "panel".into(),
        };
        let message = failure(&job, None, error.into()).to_string();
        assert!(
            message.contains("panel is 1479.991 × 1720.0 mm"),
            "{message}"
        );
        assert!(
            message.contains("1480.0 × 2980.0 mm inside its margins"),
            "{message}"
        );
        assert!(
            message.contains("0.005 mm reserved at each edge"),
            "{message}"
        );
        assert!(message.contains("1479.99 × 2979.99 mm"), "{message}");
    }
}
