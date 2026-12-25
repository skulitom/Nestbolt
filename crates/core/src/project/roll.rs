//! Rolls: sheets that are as long as the parts need. A search lays parts out from the end of a
//! roll; whatever comes after it, such as the check, the files and a quote, is about the piece
//! that the layout needs, which is cut off there.
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;

use nestbolt_validator::job::{Layout, Stock, validate};
use nestbolt_validator::{Footprint, GRID};

use super::keep::usable_area;
use super::*;
use crate::construct::{Options, angles, proxy_points};
use crate::curves::{bounds, part_area};
use crate::sheets::{SheetResult, without_quota};

/// How much a roll has when nobody says it: more than is laid out at once.
pub(super) const AS_LONG_AS_NEEDED_MM: f64 = 100_000.0;

/// A piece to cut off a roll.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct CutOff {
    /// The sheet of the layout that it is.
    pub sheet_id: String,
    /// The width of the roll.
    pub width_mm: f64,
    pub length_mm: f64,
}

/// `pieces` in words, for a summary: " Cut 4.75 m off the roll."
pub fn cut_off_note(pieces: &[CutOff]) -> String {
    let mut rolls: Vec<(f64, Vec<String>)> = vec![];
    for piece in pieces {
        // Up to the next centimetre: nobody measures closer, and too short is worse.
        let length = format!("{} m", (piece.length_mm / 10.0 - 1e-6).ceil() / 100.0);
        match rolls.iter_mut().find(|r| r.0 == piece.width_mm) {
            Some((_, lengths)) => lengths.push(length),
            None => rolls.push((piece.width_mm, vec![length])),
        }
    }
    let mut note = String::new();
    for (width, lengths) in &rolls {
        let which = match rolls.len() {
            1 => String::new(),
            _ => format!(" that is {width} mm wide"),
        };
        write!(note, " Cut {} off the roll{which}.", lengths.join(" and ")).expect("string write");
    }
    note
}

impl Request {
    /// Gives every roll of `job` the length that the parts can need of it, and returns how much there
    /// is of each. On a hundred metres a search tries places that no part would ever have.
    pub(super) fn shorten_rolls(&self, job: &mut Job) -> Result<HashMap<String, f64>> {
        let mut there = HashMap::new();
        for (sheet, i) in self.sheets.iter().zip(0..).filter(|(s, _)| s.roll) {
            let stock = &job.stocks[i];
            there.insert(stock.id.clone(), stock.height);
            // Filling a roll takes all that there is of it.
            if job.mode == Mode::All {
                let reserve = self.lead_in.map_or(0.0, |o| o.length_mm + o.kerf_mm);
                let (mut enough, _) = enough(job, stock, reserve)?;
                // Beyond the parts that stay where they are.
                for p in self.keep.iter().flat_map(|k| &k.placements) {
                    if let Some(part) = job.parts.iter().find(|part| part.id == p.part_id) {
                        let at = Footprint::from_polygons(&part.geometry, job.units, p.transform)?;
                        enough =
                            enough.max(at.bounds()[3] + sheet.margins_mm.top + job.edge_clearance);
                    }
                }
                job.stocks[i].height = job.stocks[i].height.min(enough);
            }
        }
        Ok(there)
    }

    /// [`Request::prepare`] for a layout that is there already: its rolls end where the pieces that
    /// it needs are cut off.
    pub fn prepare_for(&self, library: &Library, layout: &Layout) -> Result<PreparedRequest> {
        let mut prepared = self.prepare(library)?;
        if let Cow::Owned(job) = prepared.job_for(layout)? {
            prepared.job = job;
        }
        Ok(prepared)
    }
}

/// What the parts of `job` can need of a roll, with `reserve` for the lead-ins round them. In rows,
/// each as long as its longest part, they take less than twice their boxes and one row more. Half as
/// much again leaves a search room. Also whether every part has room across the roll.
fn enough(job: &Job, roll: &Stock, reserve: f64) -> Result<(f64, bool)> {
    let gap = job.clearance + 2.0 * reserve;
    let across = roll.width - roll.margins.left - roll.margins.right - 2.0 * job.edge_clearance;
    // Margins that leave nothing of it are for the check to refuse.
    let across = across.max(1.0);
    let (mut boxes, mut longest, mut all) = (0.0, 0.0_f64, true);
    for part in &job.parts {
        let points = proxy_points(part);
        let size = |degrees: f64| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            let turned: Vec<_> = (points.iter())
                .map(|[x, y]| [cos * x - sin * y, sin * x + cos * y])
                .collect();
            let [x0, y0, x1, y1] = bounds(&turned);
            (x1 - x0, y1 - y0)
        };
        let sizes = (angles(part, Options::default())?.into_iter().take(360)).map(size);
        // The way round that takes least of the roll. What is too wide may still fit between two of
        // them, and has a row of its own then.
        let across_it = (sizes.filter(|(w, _)| *w <= across))
            .min_by(|a, b| (a.0 * a.1).total_cmp(&(b.0 * b.1)));
        let (w, h) = across_it.unwrap_or_else(|| {
            let (w, h) = size(0.0);
            (across, w.hypot(h))
        });
        all &= w + 2.0 * reserve <= across;
        boxes += f64::from(part.quantity) * (w + gap) * (h + gap);
        longest = longest.max(h + gap);
    }
    let ends = roll.margins.top + roll.margins.bottom + 2.0 * job.edge_clearance;
    Ok((3.0 * boxes / (across + gap) + 2.0 * longest + ends, all))
}

impl PreparedRequest {
    /// The stocks of `job` that a search has to look at, when one piece of a roll holds every part.
    /// Fewer sheets come first, so beside it only a sheet that may hold them all as well is of use.
    /// The search of one size then packs the parts from the end of the roll, which one of several
    /// sizes does not.
    pub(super) fn beside_a_roll(&self, job: &Job) -> Result<Option<HashSet<String>>> {
        if self.rolls.is_empty() || job.mode != Mode::All || job.stocks.len() < 2 {
            return Ok(None);
        }
        let reserve = self.lead_options.map_or(0.0, |o| o.length_mm + o.kerf_mm);
        let mut whole = HashSet::new();
        for roll in (job.stocks.iter()).filter(|s| self.rolls.contains_key(&s.id)) {
            let (enough, all) = enough(job, roll, reserve)?;
            if all && enough <= roll.height {
                whole.insert(roll.id.clone());
            }
        }
        if whole.is_empty() {
            return Ok(None);
        }
        let parts: f64 = (job.parts.iter())
            .map(|p| f64::from(p.quantity) * part_area(p))
            .sum();
        let others = job.stocks.iter().filter(|s| usable_area(s) >= parts);
        whole.extend(others.map(|s| s.id.clone()));
        Ok(Some(whole))
    }

    /// The pieces to cut off the rolls of this request for a layout, in the order of its sheets.
    /// The sheets that are cut already are off.
    pub fn cut_off(&self, layout: &Layout) -> Result<Vec<CutOff>> {
        let mut pieces = self.pieces_of_rolls(layout)?;
        pieces.retain(|piece| !self.cut.contains(&piece.sheet_id));
        Ok(pieces)
    }

    fn pieces_of_rolls(&self, layout: &Layout) -> Result<Vec<CutOff>> {
        if self.rolls.is_empty() {
            return Ok(vec![]);
        }
        let to_mm = self.job.units.to_mm();
        let parts: HashMap<&str, &Part> =
            self.job.parts.iter().map(|p| (p.id.as_str(), p)).collect();
        let mut highest = BTreeMap::<&str, f64>::new();
        // A part or a sheet that this request does not have is for the check to find.
        for p in &layout.placements {
            let sheet = layout.sheets.iter().find(|s| s.id == p.sheet_id);
            let on_roll = sheet.is_some_and(|s| self.rolls.contains_key(&s.stock_id));
            if let Some(part) = parts.get(p.part_id.as_str()).filter(|_| on_roll) {
                let there = Footprint::from_polygons(&part.geometry, self.job.units, p.transform)?;
                let top = highest.entry(&p.sheet_id).or_default();
                *top = top.max(there.bounds()[3]);
            }
        }
        let lead = self.lead_options.map_or(0.0, |o| o.length_mm + o.kerf_mm);
        let mut pieces = vec![];
        for sheet in &layout.sheets {
            let stock = self.job.stocks.iter().find(|s| s.id == sheet.stock_id);
            let top = highest.get(sheet.id.as_str());
            if let Some((stock, top)) = stock.zip(top) {
                // Beyond the parts as at any other edge, rounded up as the check rounds.
                let beyond = (self.job.edge_clearance + stock.margins.top) * to_mm;
                let length = ((top + lead + beyond) / GRID).ceil() * GRID + 2.0 * GRID;
                pieces.push(CutOff {
                    sheet_id: sheet.id.clone(),
                    width_mm: stock.width * to_mm,
                    length_mm: length.min(self.rolls[&stock.id] * to_mm),
                });
            }
        }
        Ok(pieces)
    }

    /// This request's job, or a copy of it with every roll as long as the longest piece that
    /// `layout` needs of it: the job of what is cut and written.
    pub fn job_for(&self, layout: &Layout) -> Result<Cow<'_, Job>> {
        let pieces = self.pieces_of_rolls(layout)?;
        let mut job = Cow::Borrowed(&self.job);
        for sheet in &layout.sheets {
            if let Some(piece) = pieces.iter().find(|p| p.sheet_id == sheet.id) {
                let of_it = (layout.sheets.iter()).filter(|s| s.stock_id == sheet.stock_id);
                let longest = (of_it)
                    .filter_map(|s| pieces.iter().find(|p| p.sheet_id == s.id))
                    .fold(piece.length_mm, |most, p| most.max(p.length_mm));
                let to_mm = job.units.to_mm();
                let stocks = &mut job.to_mut().stocks;
                if let Some(stock) = stocks.iter_mut().find(|s| s.id == sheet.stock_id) {
                    stock.height = longest / to_mm;
                }
            }
        }
        Ok(job)
    }

    /// What a nest found, with the figures of the pieces that are cut off its rolls, and not of
    /// all that a roll has.
    pub(super) fn off_the_rolls(
        &self,
        (mut result, mut report): (SheetResult, CuttingReport),
    ) -> Result<(SheetResult, CuttingReport)> {
        let layout = &result.layout;
        let job = match self.job_for(layout)? {
            Cow::Borrowed(_) => return Ok((result, report)),
            Cow::Owned(job) => job,
        };
        report.cut_off = self.cut_off(layout)?;
        if let Some(missing) = &mut report.missing {
            let held = self.report_on(&without_quota(&job), layout)?.validation;
            if let Some(metrics) = &held.metrics {
                missing.metrics = metrics.clone();
            }
            report.held = report.held.map(|_| held);
            report.validation = validate(&job, layout)?;
        } else {
            report.validation = self.report_on(&job, layout)?.validation;
        }
        result.validation = report.validation.clone();
        Ok((result, report))
    }
}
