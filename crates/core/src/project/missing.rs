//! What a nest has no place for, why, and what helps: the data and the words
//! that every surface shows.
use std::collections::HashSet;

use super::*;
use crate::construct::{Unfit, misfits};
use crate::sheets::{Incomplete, NoLayout, SheetResult};
use nestbolt_validator::job::{Layout, Metrics, usable_stock};

/// Why copies of a part have no place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MissingReason {
    /// The part is larger than every sheet at the angles it may have. Certain.
    TooLarge,
    /// The parts cover more than the sheets have, so some must be missing. Certain.
    TooLittleArea,
    /// No place was found. That does not prove that there is none: more time, a
    /// smaller spacing or one more sheet can help.
    NotFound,
}

/// A part with copies that have no place.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct MissingPart {
    pub id: String,
    /// Copies without a place.
    pub missing: u32,
    /// Copies the request asks for.
    pub requested: u32,
    /// The size of one copy as it is drawn.
    pub width_mm: f64,
    pub height_mm: f64,
    pub reason: MissingReason,
}

/// Areas that show, before any search, that the sheets are too few.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
pub struct Shortage {
    /// What the copies still to place cover at the least.
    pub parts_mm2: f64,
    /// What the sheets for them have inside their margins, less their defects.
    pub sheets_mm2: f64,
    /// How many sheets that is.
    pub sheets: u32,
    /// Sheets of the largest size that `parts_mm2` needs at the least.
    pub sheets_needed: u32,
}

/// What a nest in mode `all` has no place for.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Missing {
    /// `too_large` when that holds for everything that is missing, otherwise
    /// `too_little_area` or `not_found`.
    pub reason: MissingReason,
    /// The same in words, with what helps. A failure has them as its own message.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
    /// False for a nest that was refused at once, because it is certain that it
    /// cannot hold every part. Its layout holds only the kept parts, if any, and
    /// `parts` names only the parts that are too large.
    pub searched: bool,
    /// The parts with copies that have no place, in the request's order.
    pub parts: Vec<MissingPart>,
    /// Width and height of the largest sheet inside its margins and edge spacing.
    pub largest_sheet_mm: [f64; 2],
    /// Only when the sheets are certainly too few.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<Shortage>,
    /// The figures of what has a place. `validation` has none, because the layout
    /// is not complete.
    pub metrics: Metrics,
    /// `message` without the names and numbers that a summary has already.
    #[serde(skip)]
    why: String,
}

impl Missing {
    /// What to add to a result's summary: why parts are missing, and what helps.
    pub fn note(&self) -> String {
        let mut letters = self.why.chars();
        let first: String = letters
            .next()
            .into_iter()
            .flat_map(char::to_uppercase)
            .collect();
        format!(" {first}{}.", letters.as_str())
    }
}

/// A nest without a place for every part, for a request that does not allow that.
#[derive(Debug)]
pub struct NotAllPlaced {
    /// The best layout found. It is empty when the time ended with nothing placed.
    pub result: SheetResult,
    /// Its report, which says that it is not complete.
    pub report: CuttingReport,
    pub missing: Missing,
}

impl std::fmt::Display for NotAllPlaced {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.missing.message)
    }
}

impl std::error::Error for NotAllPlaced {}

impl NotAllPlaced {
    /// For a surface that shows an incomplete layout as data: the best layout found
    /// in place of this error. Its report says that it is not valid, and what it lacks.
    pub fn or_its_layout(
        found: Result<(SheetResult, CuttingReport)>,
    ) -> Result<(SheetResult, CuttingReport)> {
        found.or_else(|error| {
            let unplaced = error.downcast::<Self>()?;
            Ok((unplaced.result, unplaced.report))
        })
    }

    /// What allowing missing parts gives, for a surface where `allow` does that,
    /// such as "add --allow-missing". `None` when it would give nothing.
    pub fn next_step(&self, allow: &str) -> Option<String> {
        let Missing { metrics, parts, .. } = &self.missing;
        let missing: u32 = parts.iter().map(|part| part.missing).sum();
        let gives = match self.missing.reason {
            _ if self.missing.searched && self.result.layout.placements.is_empty() => return None,
            _ if self.missing.searched => "keep the layout that was found",
            MissingReason::TooLarge if missing >= metrics.requested_parts => return None,
            MissingReason::TooLarge => "nest the other parts",
            _ => "place as many parts as fit",
        };
        Some(format!("To {gives}, {allow}"))
    }
}

/// What is certain about a nest of every part before any search.
#[derive(Clone, Debug, Default)]
pub(super) struct Limits {
    /// Parts with copies still to place that fit no sheet.
    pub too_large: HashSet<String>,
    pub short: Option<Shortage>,
}

impl Limits {
    fn reason(&self, id: &str) -> MissingReason {
        if self.too_large.contains(id) {
            MissingReason::TooLarge
        } else if self.short.is_some() {
            MissingReason::TooLittleArea
        } else {
            MissingReason::NotFound
        }
    }
}

/// How a layout came to lack parts.
#[derive(Clone, Copy, Debug)]
pub(super) enum Ended {
    /// The nest was refused before a search.
    AtOnce,
    /// The search used its budget of this many seconds.
    Searched(f64),
    /// The time, this many seconds, ended before every part had been tried.
    CutShort(f64),
    /// It was stopped by hand.
    Stopped,
    /// These sheets are full, and there are no others.
    Full(&'static str),
    /// It is a layout from a file.
    Given,
}

/// "2 × bracket, 1 × side and 5 more parts": the first few by name, and how many
/// copies there are of the others.
fn listed<'a>(copies: impl IntoIterator<Item = (u32, &'a str)>) -> String {
    let copies: Vec<_> = copies.into_iter().collect();
    let shown = if copies.len() > 4 { 3 } else { copies.len() };
    let named = copies[..shown].iter();
    let mut names: Vec<_> = named.map(|(n, name)| format!("{n} × {name}")).collect();
    let more: u32 = copies[shown..].iter().map(|(n, _)| n).sum();
    if more > 0 {
        names.push(format!("{more} more part{}", plural(more)));
    }
    joined(&names)
}

/// "a, b and c"
fn joined(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

fn plural(n: u32) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// The parts with copies that `layout` does not hold, in the job's order.
pub(super) fn not_placed<'j>(job: &'j Job, layout: &Layout) -> Vec<(u32, &'j Part)> {
    let mut placed = HashMap::<&str, u32>::new();
    for p in &layout.placements {
        *placed.entry(p.part_id.as_str()).or_default() += 1;
    }
    let left = |part: &Part| {
        let placed = placed.get(part.id.as_str()).copied().unwrap_or(0);
        part.quantity.saturating_sub(placed)
    };
    let parts = job.parts.iter().map(|part| (left(part), part));
    parts.filter(|(copies, _)| *copies > 0).collect()
}

/// "2 × bracket and 1 × side"
pub(super) fn names(copies: &[(u32, &Part)]) -> String {
    listed(copies.iter().map(|(n, part)| (*n, part.id.as_str())))
}

/// "2 × bracket and 1 × side are missing"
pub(super) fn are_missing(copies: &[(u32, &Part)]) -> String {
    let total: u32 = copies.iter().map(|(n, _)| n).sum();
    let verb = if total == 1 { "is" } else { "are" };
    format!("{} {verb} missing", names(copies))
}

/// Width and height of a part as drawn.
pub(super) fn size(part: &Part) -> [f64; 2] {
    let outer = part.geometry.iter().flat_map(|g| g.outer.iter().copied());
    let b = crate::curves::bounds(&outer.collect::<Vec<_>>());
    [b[2] - b[0], b[3] - b[1]]
}

/// Width and height of the largest sheet inside its margins.
fn largest_sheet(job: &Job) -> [f64; 2] {
    let sizes = job.stocks.iter().filter(|s| s.count != Some(0)).map(|s| {
        let m = &s.margins;
        [
            (s.width - m.left - m.right).max(0.0),
            (s.height - m.bottom - m.top).max(0.0),
        ]
    });
    let area = |size: &[f64; 2]| size[0] * size[1];
    sizes
        .max_by(|a, b| area(a).total_cmp(&area(b)))
        .unwrap_or_default()
}

/// The least area a copy covers. Components of a LightBurn unit may lie on each
/// other, so only the largest one is certain.
fn least_area(part: &Part) -> f64 {
    let areas = part.geometry.iter().map(crate::curves::polygon_area);
    areas.fold(0.0, f64::max)
}

/// Whether a part fits a plain sheet so tightly that only the start with rectangles
/// (`quick_start`) places it, which needs no room for rounding. The search decides
/// about such a part.
fn fits_to_a_hair(job: &Job, part: &Part) -> bool {
    let plain = |s: &&Stock| s.count != Some(0) && s.outline.is_empty() && s.defects.is_empty();
    job.stocks.iter().filter(plain).any(|stock| {
        let mut stock = stock.clone();
        let m = &mut stock.margins;
        for side in [&mut m.left, &mut m.right, &mut m.bottom, &mut m.top] {
            *side += job.edge_clearance;
        }
        crate::curves::fits_somehow(part, &stock)
    })
}

impl PreparedRequest {
    /// What is certain before any search. Sheets that are already cut take nothing
    /// more, and the copies on them are done.
    pub(super) fn limits(&self) -> Result<Limits> {
        let mut limits = Limits::default();
        let mut open = self.collision_job().unwrap_or(&self.job).clone();
        // Copies on any kept sheet, and on the ones that are cut.
        let (mut kept, mut done) = (HashMap::<&str, u32>::new(), HashMap::<&str, u32>::new());
        if let Some(keep) = &self.keep {
            for sheet in keep.sheets.iter().filter(|s| self.cut.contains(&s.id)) {
                for stock in open.stocks.iter_mut().filter(|s| s.id == sheet.stock_id) {
                    stock.count = stock.count.map(|n| n.saturating_sub(1));
                }
            }
            for p in &keep.placements {
                *kept.entry(&p.part_id).or_default() += 1;
                if self.cut.contains(&p.sheet_id) {
                    *done.entry(&p.part_id).or_default() += 1;
                }
            }
        }
        let left = |part: &Part, placed: &HashMap<&str, u32>| {
            let placed = placed.get(part.id.as_str()).copied().unwrap_or(0);
            part.quantity.saturating_sub(placed)
        };
        if open.stocks.iter().any(|s| s.count != Some(0)) {
            let large = misfits(&open)?.into_iter().map(|index| &open.parts[index]);
            let waiting = large.filter(|p| left(p, &kept) > 0 && !fits_to_a_hair(&open, p));
            limits.too_large = waiting.map(|p| p.id.clone()).collect();
        } else if self.cut.is_empty() {
            // The search refuses a request without a single sheet.
            return Ok(limits);
        }
        let (mut given, mut sheets, mut largest) = (0.0, 0_u32, 0.0_f64);
        for stock in &open.stocks {
            let inside = usable_stock(stock, open.units)
                .with_context(|| format!("invalid stock {}", stock.id))?;
            let area = inside.map_or(0.0, |inside| inside.area());
            let Some(count) = stock.count else {
                return Ok(limits);
            };
            given += f64::from(count) * area;
            sheets = sheets.saturating_add(count);
            largest = largest.max(area);
        }
        let parts = self.job.parts.iter();
        let needed: f64 = parts
            .filter(|p| !limits.too_large.contains(&p.id))
            .map(|p| f64::from(left(p, &done)) * least_area(p))
            .sum();
        // Parts that cover the sheets to the last bit are left to the search.
        if needed > given * (1.0 + 1e-5) {
            limits.short = Some(Shortage {
                parts_mm2: needed,
                sheets_mm2: given,
                sheets,
                sheets_needed: (needed / largest.max(f64::MIN_POSITIVE)).ceil() as u32,
            });
        }
        Ok(limits)
    }

    /// The parts with copies that `layout` does not hold, and why.
    pub(super) fn missing_parts(&self, layout: &Layout, limits: &Limits) -> Vec<MissingPart> {
        let parts = not_placed(&self.job, layout).into_iter();
        let missing_part = |(missing, part): (u32, &Part)| {
            let [width_mm, height_mm] = size(part);
            MissingPart {
                id: part.id.clone(),
                missing,
                requested: part.quantity,
                width_mm,
                height_mm,
                reason: limits.reason(&part.id),
            }
        };
        parts.map(missing_part).collect()
    }

    /// What `layout` lacks, as data and in words. `metrics` are those of what it
    /// holds.
    pub(super) fn missing(
        &self,
        layout: &Layout,
        metrics: Metrics,
        limits: &Limits,
        ended: Ended,
    ) -> Missing {
        let mut parts = self.missing_parts(layout, limits);
        let searched = !matches!(ended, Ended::AtOnce);
        if !searched {
            // Any of the others can be the ones that find no place.
            parts.retain(|p| p.reason == MissingReason::TooLarge);
        }
        let reason = match parts.iter().find(|p| p.reason != MissingReason::TooLarge) {
            Some(part) => part.reason,
            None if limits.short.is_some() => MissingReason::TooLittleArea,
            None => MissingReason::TooLarge,
        };
        let edge = 2.0 * self.job.edge_clearance;
        let [why, holds, help] = self.explain(&parts, metrics.placed_parts, limits, ended);
        Missing {
            reason,
            message: [&why[..], &holds, &help].concat().join(". "),
            why: [why, help].concat().join(". "),
            searched,
            parts,
            largest_sheet_mm: largest_sheet(&self.job).map(|side| (side - edge).max(0.0)),
            area: limits.short,
            metrics,
        }
    }

    /// Why parts are missing, then what the layout holds, and then what helps besides,
    /// in sentences without a full stop.
    fn explain(
        &self,
        parts: &[MissingPart],
        placed: usize,
        limits: &Limits,
        ended: Ended,
    ) -> [Vec<String>; 3] {
        let job = &self.job;
        let too_large = |p: &&MissingPart| p.reason == MissingReason::TooLarge;
        let (large, others): (Vec<_>, Vec<_>) = parts.iter().partition(too_large);
        let (mut why, mut help) = (vec![], vec![]);
        if !large.is_empty() {
            why.push(self.too_large(&large));
        }
        if let Some(short) = &limits.short {
            why.push(self.too_little_area(short));
        } else if !others.is_empty() {
            why.push(match ended {
                Ended::Full(sheets) => Incomplete::full(sheets),
                Ended::Searched(seconds) if placed == 0 => NoLayout { seconds }.to_string(),
                Ended::Searched(seconds) => Incomplete::out_of_time(seconds),
                Ended::CutShort(seconds) => {
                    format!("{seconds} s were not enough to try every part: allow more time")
                }
                Ended::Stopped => "the search was stopped before every part had a place".into(),
                Ended::AtOnce | Ended::Given => "the layout does not hold every part".into(),
            });
            let could = matches!(ended, Ended::Full(_) | Ended::Searched(_));
            if could && placed > 0 && job.clearance > 0.1 {
                help.push("A smaller spacing can help too".into());
            }
        }
        if placed == 0 || matches!(ended, Ended::AtOnce) {
            return [why, vec![], help];
        }
        let total: u32 = job.parts.iter().map(|p| p.quantity).sum();
        let mut holds = match ended {
            Ended::Given => format!("It holds {placed} of {total} parts"),
            _ => format!("The best layout found holds {placed} of {total} parts"),
        };
        // One size with a count: how many sheets the same density would take.
        if let [Stock { count: Some(n), .. }] = &job.stocks[..]
            && large.is_empty()
            && matches!(ended, Ended::Full(_) | Ended::Searched(_))
        {
            let sheets = (f64::from(total) * f64::from(*n) / placed as f64).ceil();
            holds += &format!("; at that rate all of them take about {sheets} sheets");
        }
        let mut holds = vec![holds];
        if !others.is_empty() {
            let names = listed(others.iter().map(|p| (p.missing, p.id.as_str())));
            holds.push(format!("Missing: {names}"));
        }
        [why, holds, help]
    }

    /// Every part that fits no sheet, with its size and the sheet's.
    fn too_large(&self, parts: &[&MissingPart]) -> String {
        let shapes = self.collision_job().map(|job| &job.parts);
        let sizes = |p: &MissingPart| {
            let drawn = format!("{:.1} × {:.1} mm", p.width_mm, p.height_mm);
            let shape = shapes.and_then(|parts| parts.iter().find(|q| q.id == p.id));
            match shape.map(size) {
                Some([w, h]) if w > p.width_mm + 0.05 || h > p.height_mm + 0.05 => {
                    format!("{drawn}, with its lead-ins {w:.1} × {h:.1} mm")
                }
                _ => drawn,
            }
        };
        let [w, h] = largest_sheet(&self.job);
        let mut sheet = format!("the largest sheet has {w:.1} × {h:.1} mm inside its margins");
        let edge = 2.0 * self.job.edge_clearance;
        if edge > 0.1 {
            let (w, h) = ((w - edge).max(0.0), (h - edge).max(0.0));
            sheet += &format!(", {w:.1} × {h:.1} mm with the edge spacing taken off");
        }
        if let [part] = parts {
            let id = &part.id;
            let unfit = Unfit { part: id.clone() };
            return format!("{unfit}. {id} is {}; {sheet}", sizes(part));
        }
        let shown = parts.iter().take(20);
        let mut names: Vec<_> = shown.map(|p| format!("{} ({})", p.id, sizes(p))).collect();
        if parts.len() > names.len() {
            names.push(format!("{} more", parts.len() - names.len()));
        }
        format!(
            "{} parts do not fit any sheet at their allowed rotations, and more time will not help: \
             {}; {sheet}",
            parts.len(),
            joined(&names)
        )
    }

    fn too_little_area(&self, short: &Shortage) -> String {
        let (needed, given) = (short.parts_mm2, short.sheets_mm2);
        if short.sheets == 0 {
            return format!(
                "every sheet is already cut, and the parts still to place cover {needed:.0} mm²: \
                 add sheets or ask for fewer parts"
            );
        }
        format!(
            "the parts cannot fit: they cover {needed:.0} mm² and the {} sheet{} {} {} {given:.0} mm² \
             inside the margins, so more time will not help. At least {} sheets of the largest size are needed; \
             add sheets or ask for fewer parts",
            short.sheets,
            plural(short.sheets),
            if self.cut.is_empty() {
                "given"
            } else {
                "not cut yet"
            },
            if short.sheets == 1 { "has" } else { "have" },
            short.sheets_needed,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_parts_are_named_and_a_long_list_ends_with_a_count() {
        let names = |copies: &[(u32, &str)]| listed(copies.iter().copied());
        assert_eq!(names(&[(2, "bracket")]), "2 × bracket");
        assert_eq!(
            names(&[(2, "bracket"), (1, "side")]),
            "2 × bracket and 1 × side"
        );
        let four = [(2, "a"), (1, "b"), (3, "c"), (1, "d")];
        assert_eq!(names(&four), "2 × a, 1 × b, 3 × c and 1 × d");
        let five = [(2, "a"), (1, "b"), (3, "c"), (1, "d"), (4, "e")];
        assert_eq!(names(&five), "2 × a, 1 × b, 3 × c and 5 more parts");
        assert_eq!(names(&five[..4]), names(&four));
    }
}
