//! Says what to change when a search fails, with the sizes and areas that
//! decide it. The search's own message comes first and stays as it is.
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

/// Use the original part and stock, after the search has mapped any filled
/// host back to its own id. Polygon jobs can be in inches or unitless.
fn sizes(job: &Job, unfit: &Unfit) -> Option<String> {
    let part = job.parts.iter().find(|p| p.id == unfit.part)?;
    let largest = largest(job)?;
    let unit = match job.units {
        Units::Mm => " mm",
        Units::Inch => " in",
        Units::Unitless => "",
    };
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
    match sizes(job, &unfit) {
        Some(detail) => anyhow::anyhow!(detail).context(unfit),
        None => unfit.into(),
    }
}

/// Project requests and their areas are always in millimetres.
pub(crate) fn failure(job: &Job, error: anyhow::Error) -> anyhow::Error {
    if let Some(unfit) = error.downcast_ref::<Unfit>() {
        return match sizes(job, unfit) {
            Some(detail) => anyhow::anyhow!("{error:#}. {detail}"),
            None => error,
        };
    }
    let Some(largest) = largest(job) else {
        return error;
    };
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
        return anyhow::anyhow!(
            "the parts cannot fit: they cover {needed:.0} mm² and the {sheets} sheet{} given {} {given:.0} mm² \
             inside the margins, so more time will not help. At least {:.0} sheets of the largest size are needed; \
             add sheets or ask for fewer parts",
            if sheets == 1 { "" } else { "s" },
            if sheets == 1 { "has" } else { "have" },
            (needed / area(largest)).ceil()
        );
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
    fn a_near_miss_shows_the_actual_width_and_the_allowance_at_both_edges() {
        let mut job: Job =
            serde_json::from_str(include_str!("../../../examples/edge-fit-job.json")).unwrap();
        job.parts[0].geometry = vec![nestbolt_validator::job::rectangle(
            0.0, 0.0, 1479.991, 1720.0,
        )];
        let error = crate::construct::Unfit {
            part: "panel".into(),
        };
        let message = failure(&job, error.into()).to_string();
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
