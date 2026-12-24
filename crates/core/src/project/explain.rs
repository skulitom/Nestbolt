//! Says what to change when a search fails, with the sizes and areas that
//! decide it. The search's own message comes first and stays as it is.
use super::*;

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

/// The least area a copy covers. Components of a LightBurn unit may lie on each
/// other, so only the largest one is certain.
fn least_area(part: &Part) -> f64 {
    part.geometry
        .iter()
        .map(crate::curves::polygon_area)
        .fold(0.0, f64::max)
}

pub(super) fn failure(job: &Job, error: anyhow::Error) -> anyhow::Error {
    if crate::control::was_stopped(&error) {
        return error;
    }
    let largest = job
        .stocks
        .iter()
        .filter(|s| s.count != Some(0))
        .map(usable)
        .max_by(|a, b| area(*a).total_cmp(&area(*b)));
    let Some(largest) = largest.filter(|s| area(*s) > 0.0) else {
        return error;
    };
    if let Some(unfit) = error.downcast_ref::<crate::construct::Unfit>() {
        let Some(part) = job.parts.iter().find(|p| p.id == unfit.part) else {
            return error;
        };
        let points: Vec<_> = part
            .geometry
            .iter()
            .flat_map(|g| g.outer.iter().copied())
            .collect();
        let b = crate::curves::bounds(&points);
        let message = format!(
            "{error:#}. {} is {:.1} × {:.1} mm; the largest sheet has {:.1} × {:.1} mm inside its margins",
            part.id,
            b[2] - b[0],
            b[3] - b[1],
            largest[0],
            largest[1]
        );
        return Failure::part(FailureCode::PartTooLarge, &part.id, message).into();
    }
    let needed: f64 = job
        .parts
        .iter()
        .map(|p| f64::from(p.quantity) * least_area(p))
        .sum();
    // None when any size is unlimited.
    let given = job.stocks.iter().try_fold((0.0, 0), |(sum, n), s| {
        s.count
            .map(|c| (sum + f64::from(c) * area(usable(s)), n + c))
    });
    if job.mode == Mode::All
        && let Some((given, sheets)) = given
        && needed > given
    {
        let message = format!(
            "the parts cannot fit: they cover {needed:.0} mm² and the {sheets} sheet{} given {} {given:.0} mm² \
             inside the margins, so more time will not help. At least {:.0} sheets of the largest size are needed; \
             add sheets or ask for fewer parts",
            if sheets == 1 { "" } else { "s" },
            if sheets == 1 { "has" } else { "have" },
            (needed / area(largest)).ceil()
        );
        return Failure::new(FailureCode::PartsMissing, message).into();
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
        let message =
            format!("{error:#}. The best layout found holds {placed} of {total} parts{rate}");
        return Failure::new(FailureCode::PartsMissing, message).into();
    }
    error
}
