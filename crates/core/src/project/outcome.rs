//! A nest's result in words, for people and agents.
use nestbolt_validator::{
    Footprint, RigidTransform,
    job::{Job, Layout, Mode, Placement, Report, Rotations, Stock},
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
             upright ({}). If the grain runs along the long side of both, swap width_mm and height_mm of one kind (or give \
             its drawing turn_degrees 90) and nest again.",
            some(&flat),
            some(&upright)
        )
    })
}

/// Offcuts are kept at the top of a sheet. On a long sheet that lies flat and
/// has much left, one across the short side is often worth more: say how.
fn short_side_note(job: &Job, layout: &Layout, last: &Stock, id: &str) -> Option<String> {
    let on_it = layout.placements.iter().filter(|p| p.sheet_id == id);
    let covered: f64 = on_it
        .filter_map(|p| job.parts.iter().find(|part| part.id == p.part_id))
        .flat_map(|part| part.geometry.iter().map(crate::curves::polygon_area))
        .sum();
    (last.width > 1.3 * last.height && covered < 0.7 * last.width * last.height).then(|| {
        " The offcut is always kept at the top. For one across the short side, make the sheet stand upright (swap \
         width_mm and height_mm, and turn the rotations of parts that follow the grain); the cut files then stand \
         upright too.".to_owned()
    })
}

/// The result in words, so that its two percentages are not mistaken for each other.
pub fn outcome(job: &Job, layout: &Layout, report: &Report) -> String {
    told(job, layout, report, Left::Strip)
}

/// The same for a finished nest, whose offcut line and skeleton cuts say what is left.
pub fn outcome_as_cut(job: &Job, layout: &Layout, cutting: &super::CuttingReport) -> String {
    let last = (cutting.validation.metrics.as_ref()).and_then(|m| m.last_sheet_id.as_deref());
    let left = match last {
        Some(id) if cutting.behind_line(id).is_some() => Left::BehindLine,
        Some(id) if cutting.nothing_left(id) => Left::Nothing,
        _ => Left::Strip,
    };
    told(job, layout, &cutting.as_cut(), left)
}

/// What is left of the last sheet.
#[derive(Clone, Copy, PartialEq)]
enum Left {
    /// The strip above its parts.
    Strip,
    BehindLine,
    Nothing,
}

fn told(job: &Job, layout: &Layout, report: &Report, left: Left) -> String {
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
    if left == Left::BehindLine {
        text += &format!(
            ", or {:.1}% of the material used when what the offcut line cuts off {} is kept",
            100.0 * m.utilization,
            m.last_sheet_id.as_deref().unwrap_or_default()
        );
    } else if let Some(last) = last.filter(|_| left == Left::Strip && m.trailing_offcut_area > 0.0)
    {
        text += &format!(
            ", or {:.1}% of the material used when the top {} × {:.1} mm of {} is kept as an offcut",
            100.0 * m.utilization,
            short(last.width),
            last.height - m.last_sheet_used_height,
            m.last_sheet_id.as_deref().unwrap_or("the last sheet")
        );
    }
    text += ".";
    // Only a fill mode may leave a design out, and the total does not say which.
    let placed = |id: &str| layout.placements.iter().any(|p| p.part_id == id);
    let without: Vec<_> = (job.parts.iter())
        .filter(|p| !placed(&p.id))
        .map(|p| p.id.as_str())
        .collect();
    if !without.is_empty() {
        let more = match without.len().saturating_sub(10) {
            0 => String::new(),
            n => format!(" and {n} more"),
        };
        text += &format!(
            " Without a copy in this layout: {}{more}.",
            without[..without.len().min(10)].join(", ")
        );
    }
    let id = m.last_sheet_id.as_deref().unwrap_or_default();
    text += &last
        .filter(|_| left == Left::Strip)
        .and_then(|s| short_side_note(job, layout, s, id))
        .unwrap_or_default();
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

/// Whether two sheets hold the same parts in the same places, to a thousandth
/// of a millimetre, whatever their order and copy numbers.
fn same_places(a: &[&Placement], b: &[&Placement], to_mm: f64) -> bool {
    let near = |a: &Placement, b: &Placement| {
        let ([x, y], [u, v]) = (a.transform.translation, b.transform.translation);
        let turn = (a.transform.rotation_radians - b.transform.rotation_radians)
            .rem_euclid(std::f64::consts::TAU);
        a.part_id == b.part_id
            && a.transform.mirrored == b.transform.mirrored
            && (x - u).abs().max((y - v).abs()) * to_mm <= 1e-3
            && turn.min(std::f64::consts::TAU - turn) <= 1e-6
    };
    let mut left = b.to_vec();
    a.len() == b.len()
        && a.iter().all(|p| {
            let found = left.iter().position(|q| near(p, q));
            found.map(|i| left.swap_remove(i)).is_some()
        })
}

/// Sheets that hold the same parts in the same places: the first of each kind
/// with the others, so that its cut file serves for all of them. `cut` sheets
/// have no files and are left out.
pub fn same_sheets<'a>(layout: &'a Layout, cut: &[String]) -> Vec<(&'a str, Vec<&'a str>)> {
    let mut held = std::collections::HashMap::<&str, Vec<&Placement>>::new();
    for p in &layout.placements {
        held.entry(&p.sheet_id).or_default().push(p);
    }
    let to_mm = layout.units.to_mm();
    let mut kinds: Vec<(&str, Vec<&Placement>)> = vec![];
    let mut same: Vec<(&str, Vec<&str>)> = vec![];
    for sheet in layout.sheets.iter().filter(|s| !cut.contains(&s.id)) {
        let on_it = held.remove(sheet.id.as_str()).unwrap_or_default();
        let kind = kinds.iter().position(|(stock, first)| {
            *stock == sheet.stock_id && same_places(first, &on_it, to_mm)
        });
        if let Some(kind) = kind {
            same[kind].1.push(&sheet.id);
        } else {
            kinds.push((&sheet.stock_id, on_it));
            same.push((&sheet.id, vec![]));
        }
    }
    same.retain(|(_, others)| !others.is_empty());
    same
}

/// [`same_sheets`] in words, or nothing when every sheet is different.
pub fn same_sheets_note(layout: &Layout, cut: &[String]) -> String {
    let same = same_sheets(layout, cut);
    if same.is_empty() {
        return String::new();
    }
    let spared: usize = same.iter().map(|(_, others)| others.len()).sum();
    let files = layout.sheets.len() - cut.len().min(layout.sheets.len());
    let list: Vec<_> = (same.iter().take(8))
        .map(|(first, others)| {
            let more = others.len().saturating_sub(6);
            let named = others[..others.len() - more].join(", ");
            let more = if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            };
            format!(
                "{first} {} times (also for {named}{more})",
                others.len() + 1
            )
        })
        .collect();
    format!(
        " Some sheets are the same, so {} different cut files are enough for {files} sheets: cut {}{}.",
        files - spared,
        list.join(", "),
        if same.len() > 8 { " and others" } else { "" }
    )
}
