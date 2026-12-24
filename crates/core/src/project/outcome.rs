//! A nest's result in words, for people and agents.
use nestbolt_validator::{
    Footprint, RigidTransform,
    job::{Job, Layout, Mode, Report, Rotations},
};

/// Thousandths of a millimetre: summaries do not need a float's last digits.
fn short(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

/// Margins count from the rectangle around a leftover. Say so when that let
/// parts closer to its own edges than the margin all four sides have.
fn near_own_edges(job: &Job, layout: &Layout) -> Option<String> {
    let mut near = 0;
    let mut wanted = 0.0_f64;
    let mut names = vec![];
    for stock in job.stocks.iter().filter(|s| !s.outline.is_empty()) {
        let m = stock.margins;
        let margin = m.left.min(m.right).min(m.bottom).min(m.top);
        if margin <= job.edge_clearance {
            continue;
        }
        let edges =
            Footprint::from_polygons(&stock.outline, job.units, RigidTransform::default()).ok()?;
        let on_it = |id: &str| {
            layout
                .sheets
                .iter()
                .any(|s| s.id == id && s.stock_id == stock.id)
        };
        let before = near;
        for p in layout.placements.iter().filter(|p| on_it(&p.sheet_id)) {
            let part = job.parts.iter().find(|part| part.id == p.part_id)?;
            let part = Footprint::from_polygons(&part.geometry, job.units, p.transform).ok()?;
            near += u32::from(part.inside(&edges, margin).ok()?.clearance_violation);
        }
        if near > before {
            wanted = wanted.max(margin);
            names.push(stock.id.as_str());
        }
    }
    (near > 0).then(|| {
        format!(
            " Check before cutting: {near} part{} closer than {} mm to the edge of {}: margins count from the \
             rectangle around it. Use edge_spacing_mm instead to keep a distance from its real outline.",
            if near == 1 { " is" } else { "s are" },
            short(wanted * job.units.to_mm()),
            names.join(", ")
        )
    })
}

/// Parts that keep to a grain, on used sheets of which some lie flat and some
/// stand upright: across it on one of them, if it runs along the long side.
fn across_the_grain(job: &Job, layout: &Layout) -> Option<String> {
    let follows = |id: &str| {
        let part = job.parts.iter().find(|part| part.id == id);
        part.is_some_and(|part| match &part.rotations {
            Rotations::List { degrees } => (degrees.iter()).all(|d| {
                ((d - degrees[0]) / 180.0 - ((d - degrees[0]) / 180.0).round()).abs() < 1e-9
            }),
            _ => false,
        })
    };
    let (mut flat, mut upright) = (vec![], vec![]);
    for sheet in &layout.sheets {
        let stock = job.stocks.iter().find(|s| s.id == sheet.stock_id)?;
        let on_it = |p: &&nestbolt_validator::job::Placement| p.sheet_id == sheet.id;
        if (layout.placements.iter().filter(on_it)).any(|p| follows(&p.part_id)) {
            match stock.width.total_cmp(&stock.height) {
                std::cmp::Ordering::Greater => flat.push(sheet.id.as_str()),
                std::cmp::Ordering::Less => upright.push(sheet.id.as_str()),
                std::cmp::Ordering::Equal => {}
            }
        }
    }
    (!flat.is_empty() && !upright.is_empty()).then(|| {
        let some = |ids: &[&str]| match ids {
            [a, b, c, _, ..] => format!("{a}, {b}, {c} and {} more", ids.len() - 3),
            _ => ids.join(", "),
        };
        format!(
            " Check the grain: parts that may not turn by 90° are on sheets that lie flat ({}) and on sheets that stand \
             upright ({}). If the grain runs along the long side of both, swap width_mm and height_mm of one kind and \
             nest again.",
            some(&flat),
            some(&upright)
        )
    })
}

/// The result in words, so that its two percentages are not mistaken for each other.
pub fn outcome(job: &Job, layout: &Layout, report: &Report) -> String {
    let Some(m) = &report.metrics else {
        return String::new();
    };
    if m.placed_parts == 0 {
        return format!(
            "None of the {} parts fits on the sheets given.",
            m.requested_parts
        );
    }
    let stock = |id: &str| job.stocks.iter().find(|s| s.id == id);
    let mut sizes = std::collections::BTreeMap::<&str, u32>::new();
    for sheet in &layout.sheets {
        *sizes.entry(sheet.stock_id.as_str()).or_default() += 1;
    }
    let size = |id: &str| {
        stock(id).map_or(String::new(), |s| {
            format!("{} × {} mm", short(s.width), short(s.height))
        })
    };
    // Two kinds of one size, such as a whole sheet and a damaged one, need their names.
    let kind = |id: &str| {
        let alike = sizes.keys().filter(|other| size(other) == size(id)).count();
        if alike > 1 {
            format!("{} ({id})", size(id))
        } else {
            size(id)
        }
    };
    let sheets = match sizes.len() {
        1 => format!(
            "{} sheet{} of {}",
            m.sheets_used,
            if m.sheets_used == 1 { "" } else { "s" },
            size(sizes.keys().next().expect("one size"))
        ),
        _ => format!(
            "{} sheets ({})",
            m.sheets_used,
            sizes
                .iter()
                .map(|(id, n)| format!("{n} of {}", kind(id)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    };
    let placed = if m.placed_parts == 1 && m.requested_parts == 1 {
        "The part is".into()
    } else if m.placed_parts as u64 == u64::from(m.requested_parts) {
        format!("All {} parts are", m.placed_parts)
    } else if job.mode == Mode::All {
        format!("{} of {} parts are", m.placed_parts, m.requested_parts)
    } else {
        format!(
            "{} parts fit (of up to {} allowed)",
            m.placed_parts, m.requested_parts
        )
    };
    let mut text = format!("{placed} on {sheets}.");
    if m.full_stock_area > 0.0 {
        text += &format!(
            " The parts cover {:.1}% of the whole sheet area",
            100.0 * m.placed_area / m.full_stock_area
        );
    }
    // The strip above the last sheet's parts is a rectangle only on a plain sheet.
    let last = layout
        .sheets
        .iter()
        .find(|s| Some(&s.id) == m.last_sheet_id.as_ref())
        .and_then(|s| stock(&s.stock_id))
        .filter(|s| s.outline.is_empty() && s.defects.is_empty());
    if let Some(last) = last.filter(|_| m.trailing_offcut_area > 0.0) {
        text += &format!(
            ", or {:.1}% of the material used when the top {} × {:.1} mm of {} is kept as an offcut",
            100.0 * m.utilization,
            short(last.width),
            last.height - m.last_sheet_used_height,
            m.last_sheet_id.as_deref().unwrap_or("the last sheet")
        );
    }
    text += ".";
    text += &near_own_edges(job, layout).unwrap_or_default();
    text += &across_the_grain(job, layout).unwrap_or_default();
    // A leftover offered to the search but not cut from: easy to miss, and maybe not what was meant.
    let unused: Vec<_> = job
        .stocks
        .iter()
        .filter(|s| s.count.is_some_and(|n| n > 0) && !sizes.contains_key(s.id.as_str()))
        .map(|s| format!("{} ({})", s.id, size(&s.id)))
        .collect();
    if !unused.is_empty() {
        text += &format!(" Not used: {}.", unused.join(", "));
    }
    text
}
