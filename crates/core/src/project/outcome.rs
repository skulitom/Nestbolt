//! A nest's result in words, for people and agents.
use nestbolt_validator::job::{Job, Layout, Mode, Report};

/// Thousandths of a millimetre: summaries do not need a float's last digits.
fn short(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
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
                .map(|(id, n)| format!("{n} of {}", size(id)))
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
