//! Shop cutting telemetry and job quoting from exact curves and validated layouts.
//!
//! Cut lengths are computed directly from exact source contours (`Contour::length`),
//! never from flattened polygons, and deduct any verified common-line savings.
//! Material area, utilization and reusable trailing offcuts come straight from the
//! independent validator metrics.
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use anyhow::{Context, Result, ensure};
use nestbolt_validator::job::{Job, Layout, validate};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::export::Outline;

/// Shop prices and machine rates.
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Pricing {
    /// Cost per sheet, for sizes without one in `stock_costs`.
    pub sheet_cost: Option<f64>,
    /// Cost per sheet by stock id: 0 for a leftover.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stock_costs: BTreeMap<String, f64>,
    /// Or the cost per square metre of sheet.
    pub material_cost_per_m2: Option<f64>,
    /// Credit the trailing offcut's share of the material cost.
    pub credit_offcut: bool,
    /// Cutting speed in mm/min, such as 1200 for a laser in plywood.
    pub cut_speed_mm_per_min: Option<f64>,
    /// Speed along score and engraving lines in mm/min. Without it, their time is left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark_speed_mm_per_min: Option<f64>,
    /// Passes along every cut, each with its own pierce (default 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passes: Option<u32>,
    /// Pierce time per cutting contour in seconds.
    pub pierce_seconds: f64,
    /// Hourly machine and operator rate; needs a speed or `pierce_seconds`.
    pub machine_rate_per_hour: Option<f64>,
    /// Fixed setup fee per job.
    pub setup_cost: f64,
    /// Code or symbol to show (default USD).
    pub currency: Option<String>,
}

impl Pricing {
    pub fn validate(&self) -> Result<()> {
        let nonneg = |name: &str, v: f64| -> Result<()> {
            ensure!(
                v.is_finite() && v >= 0.0,
                "{name} must be finite and nonnegative"
            );
            Ok(())
        };
        if let Some(c) = self.sheet_cost {
            nonneg("sheet_cost", c)?;
        }
        for (stock_id, &cost) in &self.stock_costs {
            nonneg(&format!("stock_costs[{stock_id}]"), cost)?;
        }
        if let Some(c) = self.material_cost_per_m2 {
            nonneg("material_cost_per_m2", c)?;
        }
        for (name, speed) in [
            ("cut_speed_mm_per_min", self.cut_speed_mm_per_min),
            ("mark_speed_mm_per_min", self.mark_speed_mm_per_min),
        ] {
            ensure!(
                speed.is_none_or(|speed| speed.is_finite() && speed > 0.0),
                "{name} must be finite and positive"
            );
        }
        ensure!(
            self.passes.is_none_or(|n| (1..=1000).contains(&n)),
            "passes must be from 1 to 1000"
        );
        nonneg("pierce_seconds", self.pierce_seconds)?;
        if let Some(rate) = self.machine_rate_per_hour {
            nonneg("machine_rate_per_hour", rate)?;
        }
        nonneg("setup_cost", self.setup_cost)?;
        Ok(())
    }

    fn passes(&self) -> f64 {
        f64::from(self.passes.unwrap_or(1))
    }

    fn has_any_cost(&self) -> bool {
        self.sheet_cost.is_some()
            || !self.stock_costs.is_empty()
            || self.material_cost_per_m2.is_some()
            || self.machine_rate_per_hour.is_some()
            || self.setup_cost > 0.0
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct SheetQuote {
    pub sheet_id: String,
    pub stock_id: String,
    pub width_mm: f64,
    pub height_mm: f64,
    pub placed_parts: usize,
    pub outer_contours: usize,
    pub hole_contours: usize,
    pub open_contours: usize,
    pub pierce_count: usize,
    /// Every outline, with the leads, the skeleton cuts and the offcut line if the request has them.
    pub gross_cut_length_mm: f64,
    pub common_line_saved_mm: f64,
    pub net_cut_length_mm: f64,
    pub placed_area_mm2: f64,
    pub sheet_area_mm2: f64,
    pub utilization: f64,
    pub trailing_offcut_area_mm2: f64,
    pub trailing_offcut_height_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_cut_seconds: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gross_material_cost: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offcut_credit: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub net_material_cost: Option<f64>,
    /// Score and engraving lines, which `net_cut_length_mm` leaves out.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub mark_length_mm: f64,
    /// Time for them, with a `mark_speed_mm_per_min`; not in `estimated_cut_seconds`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_mark_seconds: Option<f64>,
    /// Cut before the request changed, so its figures are not work to come.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub already_cut: bool,
}

fn is_zero(length: &f64) -> bool {
    *length == 0.0
}

/// What one design costs: material by its area, machine time by its own cuts and
/// marks, and setup in proportion to both.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct PartCost {
    pub part_id: String,
    /// What a DXF drawing calls it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub copies: usize,
    pub cost_each: f64,
}

/// Sheets of one stock that a layout uses and that have no price.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct UnpricedSheets {
    pub stock_id: String,
    pub width_mm: f64,
    pub height_mm: f64,
    pub sheets: usize,
}

/// Those of `sheets` that `unpriced` names, counted by stock.
fn unpriced_sheets(
    sheets: &[SheetQuote],
    unpriced: impl Fn(&SheetQuote) -> bool,
) -> Vec<UnpricedSheets> {
    let mut found = Vec::<UnpricedSheets>::new();
    for s in sheets.iter().filter(|s| unpriced(s)) {
        match found.iter_mut().find(|f| f.stock_id == s.stock_id) {
            Some(same) => same.sheets += 1,
            None => found.push(UnpricedSheets {
                stock_id: s.stock_id.clone(),
                width_mm: s.width_mm,
                height_mm: s.height_mm,
                sheets: 1,
            }),
        }
    }
    found
}

/// "2 of 600 × 400 mm (full), 1 of 300 × 200 mm (scrap)"
fn list_unpriced(sheets: &[UnpricedSheets]) -> String {
    let mm = |v: f64| (v * 100.0).round() / 100.0;
    let one = |s: &UnpricedSheets| {
        let (width, height) = (mm(s.width_mm), mm(s.height_mm));
        format!("{} of {width} × {height} mm ({})", s.sheets, s.stock_id)
    };
    Vec::from_iter(sheets.iter().map(one)).join(", ")
}

/// The sheets of a quote that are not cut yet.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct ToCut {
    pub sheets: usize,
    pub placed_parts: usize,
    pub total_pierces: usize,
    pub net_cut_length_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_cut_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub mark_length_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_mark_seconds: Option<f64>,
}

/// How much more, or less if negative, this layout takes than an earlier one of
/// the same order at the same prices. Setup is in both, so it is not in here.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Change {
    pub sheets: i64,
    pub placed_parts: i64,
    pub net_cut_length_mm: f64,
    /// Cutting, and scoring and engraving where that is timed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_seconds: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material_cost: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine_cost: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_cost: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct CostBreakdown {
    pub currency: String,
    pub gross_material_cost: f64,
    pub offcut_credit: f64,
    pub net_material_cost: f64,
    pub machine_cost: f64,
    pub setup_cost: f64,
    pub total_cost: f64,
    /// The average over all placed parts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_per_part: Option<f64>,
    /// Each design's own price; copies times price add up to the total.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<PartCost>,
    /// Sheets of the layout without a price: these costs leave them out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unpriced_sheets: Vec<UnpricedSheets>,
}

/// The cuts that break up the scrap between the parts, on all sheets.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
pub struct SkeletonWork {
    pub cuts: usize,
    pub length_mm: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct JobQuote {
    pub version: u32,
    pub job_name: String,
    pub sheets_used: usize,
    pub placed_parts: usize,
    pub requested_parts: u32,
    pub outer_contours: usize,
    pub hole_contours: usize,
    pub open_contours: usize,
    pub total_pierces: usize,
    pub gross_cut_length_mm: f64,
    pub common_line_saved_mm: f64,
    pub net_cut_length_mm: f64,
    pub placed_area_mm2: f64,
    pub full_stock_area_mm2: f64,
    pub material_area_mm2: f64,
    pub trailing_offcut_area_mm2: f64,
    pub utilization: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_cut_seconds: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub costs: Option<CostBreakdown>,
    /// Score and engraving lines, which `net_cut_length_mm` leaves out.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub mark_length_mm: f64,
    /// Time for them, with a `mark_speed_mm_per_min`. The machine cost has it too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_mark_seconds: Option<f64>,
    /// When some sheets are already cut: the part of the figures above that is left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_cut: Option<ToCut>,
    /// What changed since an earlier layout of the order: see `JobQuote::since`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<Change>,
    /// A machine rate or a pierce time was given without a `cut_speed_mm_per_min`:
    /// `estimated_cut_seconds` and `machine_cost` leave out the cut length.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut_uncounted: bool,
    /// The offcut figures count what the offcut line cuts off the last sheet, and not the strip
    /// above its parts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub offcut_behind_line: bool,
    /// What `skeleton_cuts` add to the cut length and the pierces above. Without an offcut line
    /// they leave nothing to credit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skeleton_cuts: Option<SkeletonWork>,
    /// What to know before the costs go to a customer, such as sheets without a price or cutting without a speed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    pub sheets: Vec<SheetQuote>,
}

/// Compute exact cutting lengths, pierce counts, material utilization and
/// optional shop cost breakdown for a validated layout.
///
/// `common_saved_mm` maps `sheet_id -> saved_length_mm` when common-line
/// analysis has been run. Pierces are counted per contour; for tool-path
/// common lines, whose export splits outlines, use `for_request`.
pub fn compute(
    job: &Job,
    layout: &Layout,
    curves: &HashMap<String, Outline>,
    common_saved_mm: Option<&HashMap<String, f64>>,
    pricing: &Pricing,
) -> Result<JobQuote> {
    let report = validate(job, layout)?;
    compute_checked(
        job,
        layout,
        &report,
        |sheet| SheetCuts {
            saved_mm: common_saved_mm
                .and_then(|m| m.get(sheet))
                .copied()
                .unwrap_or(0.0),
            ..Default::default()
        },
        pricing,
        |part| Ok(CutMetrics::from_part(part, curves)),
    )
}

/// What common-line cutting and leads change on one sheet.
#[derive(Default)]
struct SheetCuts {
    saved_mm: f64,
    lead_mm: f64,
    /// The offcut line: its length, and its paths to pierce.
    offcut_line: (f64, usize),
    /// The skeleton cuts: their length, and one pierce for each.
    skeleton: (f64, usize),
    /// Paths to pierce when the export replaces the part outlines, as with
    /// tool-path common lines; otherwise one per contour.
    pierces: Option<usize>,
}

#[derive(Default)]
struct CutMetrics {
    outer: usize,
    holes: usize,
    open: usize,
    length: f64,
    /// Score and engraving lines, in mm.
    marks_mm: f64,
}

impl CutMetrics {
    fn from_part(part: &nestbolt_validator::job::Part, curves: &HashMap<String, Outline>) -> Self {
        let mut cuts = CutMetrics::default();
        if let Some(outline) = curves.get(&part.id) {
            cuts.add_outline(outline);
        } else {
            for polygon in &part.geometry {
                cuts.add_outline(&Outline::from_polygon(polygon));
            }
        }
        cuts
    }

    fn add_outline(&mut self, outline: &Outline) {
        self.outer += 1;
        self.holes += outline.holes.len();
        self.length +=
            outline.outer.length() + outline.holes.iter().map(|c| c.length()).sum::<f64>();
    }
}

fn compute_checked(
    job: &Job,
    layout: &Layout,
    report: &nestbolt_validator::job::Report,
    sheet_cuts: impl Fn(&str) -> SheetCuts,
    pricing: &Pricing,
    cuts: impl Fn(&nestbolt_validator::job::Part) -> Result<CutMetrics>,
) -> Result<JobQuote> {
    pricing.validate()?;
    ensure!(
        report.valid,
        "cannot quote an invalid layout: {:?}",
        report.violations
    );
    let metrics = report
        .metrics
        .as_ref()
        .context("valid layout missing metrics")?;
    let scale = job.units.to_mm();
    let area_scale = scale * scale;
    let mut part_metrics = HashMap::with_capacity(job.parts.len());
    for part in &job.parts {
        let area = part
            .geometry
            .iter()
            .map(crate::curves::polygon_area)
            .sum::<f64>()
            * area_scale;
        part_metrics.insert(part.id.as_str(), (cuts(part)?, area));
    }
    let stocks: HashMap<&str, _> = job.stocks.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut sheets = Vec::with_capacity(layout.sheets.len());
    let mut total_outer = 0_usize;
    let mut total_open = 0;
    let mut total_holes = 0_usize;
    let mut total_pierces = 0_usize;
    let mut total_gross_cut = 0.0_f64;
    let mut total_saved_cut = 0.0_f64;
    let mut total_est_seconds = 0.0_f64;
    let mut any_time = false;
    let mut total_gross_mat_cost = 0.0_f64;
    let mut total_offcut_credit = 0.0_f64;
    let mut copies = HashMap::<&str, usize>::new();
    let mark_seconds = |mm: f64| {
        let speed = pricing.mark_speed_mm_per_min.filter(|_| mm > 0.0);
        speed.map(|speed| mm / speed * 60.0)
    };

    for sheet in &layout.sheets {
        let stock = stocks
            .get(sheet.stock_id.as_str())
            .with_context(|| format!("unknown stock {}", sheet.stock_id))?;
        let width_mm = stock.width * scale;
        let height_mm = stock.height * scale;
        let sheet_area_mm2 = if stock.outline.is_empty() {
            width_mm * height_mm
        } else {
            stock
                .outline
                .iter()
                .map(crate::curves::polygon_area)
                .sum::<f64>()
                * area_scale
        };

        let mut placed_parts = 0_usize;
        let mut outer_contours = 0_usize;
        let mut open_contours = 0;
        let mut hole_contours = 0_usize;
        let mut gross_cut = 0.0_f64;
        let mut placed_area = 0.0_f64;
        let mut marks_mm = 0.0_f64;
        for placement in layout.placements.iter().filter(|p| p.sheet_id == sheet.id) {
            let (pm, area) = part_metrics
                .get(placement.part_id.as_str())
                .with_context(|| format!("unknown part {}", placement.part_id))?;
            placed_parts += 1;
            outer_contours += pm.outer;
            hole_contours += pm.holes;
            open_contours += pm.open;
            gross_cut += pm.length * scale;
            placed_area += area;
            marks_mm += pm.marks_mm;
            *copies.entry(placement.part_id.as_str()).or_insert(0_usize) += 1;
        }
        let sheet_cuts = sheet_cuts(&sheet.id);
        let pierce_count = sheet_cuts
            .pierces
            .unwrap_or(outer_contours + hole_contours + open_contours)
            + sheet_cuts.offcut_line.1
            + sheet_cuts.skeleton.1;
        gross_cut += sheet_cuts.lead_mm + sheet_cuts.offcut_line.0 + sheet_cuts.skeleton.0;
        let saved = sheet_cuts.saved_mm.clamp(0.0, gross_cut);
        let net_cut = (gross_cut - saved).max(0.0);

        let is_last_offcut_sheet = metrics
            .last_sheet_id
            .as_deref()
            .is_some_and(|id| id == sheet.id);
        let trailing_offcut_area_mm2 = if is_last_offcut_sheet {
            metrics.trailing_offcut_area
        } else {
            0.0
        };
        let trailing_offcut_height_mm = if is_last_offcut_sheet {
            (height_mm - metrics.last_sheet_used_height * scale).max(0.0)
        } else {
            0.0
        };

        let dwell = pierce_count as f64 * pricing.pierce_seconds * pricing.passes();
        let est_seconds = pricing
            .cut_speed_mm_per_min
            .map(|speed| net_cut * pricing.passes() / speed * 60.0 + dwell)
            .or_else(|| (pricing.pierce_seconds > 0.0).then_some(dwell));
        if let Some(s) = est_seconds {
            total_est_seconds += s;
            any_time = true;
        }

        let gross_sheet_cost = pricing
            .stock_costs
            .get(&sheet.stock_id)
            .copied()
            .or(pricing.sheet_cost)
            .or_else(|| {
                pricing
                    .material_cost_per_m2
                    .map(|per_m2| (sheet_area_mm2 / 1_000_000.0) * per_m2)
            });
        let (offcut_credit, net_sheet_cost) = match gross_sheet_cost {
            Some(gross) => {
                let credit = if pricing.credit_offcut && sheet_area_mm2 > 0.0 {
                    gross * (trailing_offcut_area_mm2 / sheet_area_mm2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                total_gross_mat_cost += gross;
                total_offcut_credit += credit;
                (Some(credit), Some((gross - credit).max(0.0)))
            }
            None => (None, None),
        };

        let utilization = if sheet_area_mm2 > 0.0 {
            placed_area / sheet_area_mm2
        } else {
            0.0
        };

        total_outer += outer_contours;
        total_open += open_contours;
        total_holes += hole_contours;
        total_pierces += pierce_count;
        total_gross_cut += gross_cut;
        total_saved_cut += saved;

        sheets.push(SheetQuote {
            sheet_id: sheet.id.clone(),
            stock_id: sheet.stock_id.clone(),
            width_mm,
            height_mm,
            placed_parts,
            outer_contours,
            hole_contours,
            open_contours,
            pierce_count,
            gross_cut_length_mm: gross_cut,
            common_line_saved_mm: saved,
            net_cut_length_mm: net_cut,
            placed_area_mm2: placed_area,
            sheet_area_mm2,
            utilization,
            trailing_offcut_area_mm2,
            trailing_offcut_height_mm,
            estimated_cut_seconds: est_seconds,
            gross_material_cost: gross_sheet_cost,
            offcut_credit,
            net_material_cost: net_sheet_cost,
            mark_length_mm: marks_mm,
            estimated_mark_seconds: mark_seconds(marks_mm),
            already_cut: false,
        });
    }

    let total_net_cut = (total_gross_cut - total_saved_cut).max(0.0);
    let estimated_cut_seconds = any_time.then_some(total_est_seconds);
    let mark_length_mm = sheets.iter().map(|s| s.mark_length_mm).sum();
    let estimated_mark_seconds = mark_seconds(mark_length_mm);
    let costs = if pricing.has_any_cost() {
        let net_material_cost = (total_gross_mat_cost - total_offcut_credit).max(0.0);
        let seconds = estimated_cut_seconds.unwrap_or(0.0) + estimated_mark_seconds.unwrap_or(0.0);
        let machine_cost = pricing.machine_rate_per_hour.unwrap_or(0.0) * (seconds / 3600.0);
        let total_cost = net_material_cost + machine_cost + pricing.setup_cost;
        let cost_per_part =
            (metrics.placed_parts > 0).then_some(total_cost / metrics.placed_parts as f64);
        let designs: Vec<_> = (job.parts.iter())
            .filter_map(|part| Some((part.id.as_str(), *copies.get(part.id.as_str())?)))
            .map(|(id, copies)| {
                let (cuts, area) = &part_metrics[id];
                let pierces = (cuts.outer + cuts.holes + cuts.open) as f64;
                let speed = pricing.cut_speed_mm_per_min;
                let once = speed.map_or(0.0, |v| cuts.length * scale / v * 60.0)
                    + pierces * pricing.pierce_seconds;
                let seconds = once * pricing.passes() + mark_seconds(cuts.marks_mm).unwrap_or(0.0);
                (id, copies, *area, seconds)
            })
            .collect();
        let parts = part_costs(
            &designs,
            net_material_cost,
            machine_cost,
            pricing.setup_cost,
        );
        Some(CostBreakdown {
            currency: pricing.currency.clone().unwrap_or_else(|| "USD".to_owned()),
            gross_material_cost: total_gross_mat_cost,
            offcut_credit: total_offcut_credit,
            net_material_cost,
            machine_cost,
            setup_cost: pricing.setup_cost,
            total_cost,
            cost_per_part,
            parts,
            unpriced_sheets: unpriced_sheets(&sheets, |s| s.gross_material_cost.is_none()),
        })
    } else {
        None
    };
    let unpriced = costs.as_ref().map_or(&[][..], |c| &c.unpriced_sheets);
    let mut warnings = match unpriced.iter().map(|s| s.sheets).sum() {
        0_usize => vec![],
        n => vec![format!(
            "{} no price and {} not in the total: {}. Give their price, or 0 for a sheet that costs nothing.",
            if n == 1 {
                "1 sheet has".into()
            } else {
                format!("{n} sheets have")
            },
            if n == 1 { "is" } else { "are" },
            list_unpriced(unpriced)
        )],
    };
    let unknown = pricing.stock_costs.keys().map(String::as_str);
    let unknown = Vec::from_iter(unknown.filter(|id| !stocks.contains_key(id)));
    // A whole price list is right for every job as long as each sheet of the layout is in it.
    let listed = |s: &SheetQuote| pricing.stock_costs.contains_key(&s.stock_id);
    if !unknown.is_empty() && !sheets.iter().all(listed) {
        warnings.push(format!(
            "stock_costs has a price for {}, but this order has no such sheet. Its sheets: {}.",
            unknown.join(", "),
            Vec::from_iter(job.stocks.iter().map(|s| s.id.as_str())).join(", ")
        ));
    }
    let charged = pricing.machine_rate_per_hour.is_some_and(|rate| rate > 0.0);
    let cut_uncounted = pricing.cut_speed_mm_per_min.is_none()
        && total_net_cut > 0.0
        && (charged || pricing.pierce_seconds > 0.0);
    if cut_uncounted {
        warnings.push(format!(
            "The cut length is not in the time{}. Give the cutting speed to count it.",
            if charged { " or the cost" } else { "" }
        ));
    }

    Ok(JobQuote {
        version: 1,
        job_name: job.name.clone(),
        sheets_used: metrics.sheets_used,
        placed_parts: metrics.placed_parts,
        requested_parts: metrics.requested_parts,
        outer_contours: total_outer,
        hole_contours: total_holes,
        open_contours: total_open,
        total_pierces,
        gross_cut_length_mm: total_gross_cut,
        common_line_saved_mm: total_saved_cut,
        net_cut_length_mm: total_net_cut,
        placed_area_mm2: metrics.placed_area,
        full_stock_area_mm2: metrics.full_stock_area,
        material_area_mm2: metrics.material_area,
        trailing_offcut_area_mm2: metrics.trailing_offcut_area,
        utilization: metrics.utilization,
        estimated_cut_seconds,
        costs,
        mark_length_mm,
        estimated_mark_seconds,
        to_cut: None,
        change: None,
        cut_uncounted,
        offcut_behind_line: false,
        skeleton_cuts: None,
        warnings,
        sheets,
    })
}

/// Share the costs among designs, given as id, copies, area and seconds of one copy.
fn part_costs(
    designs: &[(&str, usize, f64, f64)],
    material: f64,
    machine: f64,
    setup: f64,
) -> Vec<PartCost> {
    let all = |of: fn(&(&str, usize, f64, f64)) -> f64| -> f64 {
        designs.iter().map(|d| of(d) * d.1 as f64).sum()
    };
    let (area, seconds, count) = (all(|d| d.2), all(|d| d.3), all(|_| 1.0));
    let share = |cost: f64, of: f64, whole: f64| if whole > 0.0 { cost * of / whole } else { 0.0 };
    let own = material + machine;
    (designs.iter())
        .map(|&(id, copies, a, s)| {
            let each = share(material, a, area) + share(machine, s, seconds);
            let setup = if own > 0.0 {
                share(setup, each, own)
            } else {
                share(setup, 1.0, count)
            };
            PartCost {
                part_id: id.to_owned(),
                label: None,
                copies,
                cost_each: each + setup,
            }
        })
        .collect()
}

/// Quote the original cuts and recompute cutting reservations and shared edges for this layout.
#[cfg(feature = "search")]
pub fn for_request(
    request: &crate::project::Request,
    library: &crate::project::Library,
    layout: &Layout,
    pricing: &Pricing,
) -> Result<JobQuote> {
    let prepared = request.prepare(library)?;
    let report = prepared.report(layout)?;
    let tool_paths = request.common_line.is_some_and(|c| c.tool_paths);
    let common: HashMap<&str, &crate::common_line::Report> = report
        .common_line
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|r| (r.sheet_id.as_str(), r))
        .collect();
    let mut lead_lengths = HashMap::<&str, f64>::new();
    if let Some(plan) = &report.lead_in {
        for part in &plan.parts {
            let paths = part.plan.reservations.iter().flat_map(|r| &r.paths);
            let length: f64 = paths
                .map(|path| match path {
                    nestbolt_validator::leads::Path::Line { from_mm, to_mm } => {
                        (to_mm[0] - from_mm[0]).hypot(to_mm[1] - from_mm[1])
                    }
                    nestbolt_validator::leads::Path::Arc {
                        radius_mm,
                        sweep_radians,
                        ..
                    } => radius_mm * sweep_radians.abs(),
                })
                .sum();
            *lead_lengths.entry(&part.sheet_id).or_default() += length;
        }
    }
    let originals = library.lightburn_cut_sources()?;
    let mut quote = compute_checked(
        &prepared.job,
        layout,
        &report.as_cut(),
        |sheet| SheetCuts {
            saved_mm: common.get(sheet).map_or(0.0, |r| r.saved_length_mm),
            lead_mm: lead_lengths.get(sheet).copied().unwrap_or(0.0),
            offcut_line: (report.offcut_lines.iter().flatten())
                .find(|l| l.sheet_id == sheet)
                .map_or((0.0, 0), |l| (l.length_mm, l.paths_mm.len())),
            skeleton: (report.skeleton_cuts.as_ref().and_then(|p| p.sheet(sheet)))
                .map_or((0.0, 0), |s| (s.length_mm, s.count)),
            pierces: common
                .get(sheet)
                .filter(|_| tool_paths)
                .map(|r| r.paths_with_common),
        },
        pricing,
        |part| {
            let mut cuts = CutMetrics::default();
            if let Some(sources) = &originals {
                let source = sources
                    .get(&part.id)
                    .context("missing original LightBurn cutting geometry")?;
                for outline in &source.components {
                    cuts.add_outline(outline);
                }
                cuts.open = source.open.len();
                cuts.length += source.open.iter().map(|c| c.length()).sum::<f64>();
            } else {
                let mut cuts = CutMetrics::from_part(part, &prepared.outlines);
                cuts.marks_mm = library.mark_length(&part.id);
                return Ok(cuts);
            }
            Ok(cuts)
        },
    )?;
    let last = (report.validation.metrics.as_ref()).and_then(|m| m.last_sheet_id.as_deref());
    quote.offcut_behind_line = last.is_some_and(|id| report.behind_line(id).is_some());
    quote.skeleton_cuts = report.skeleton_cuts.as_ref().map(|plan| SkeletonWork {
        cuts: plan.sheets.iter().map(|s| s.count).sum(),
        length_mm: plan.sheets.iter().map(|s| s.length_mm).sum(),
    });
    for part in quote.costs.iter_mut().flat_map(|c| &mut c.parts) {
        let drawn = library.parts.iter().find(|p| p.id == part.part_id);
        part.label = drawn.and_then(|p| p.label.clone());
    }
    if !request.cut_sheets.is_empty() {
        for sheet in &mut quote.sheets {
            sheet.already_cut = request.cut_sheets.contains(&sheet.sheet_id);
        }
        let left = || quote.sheets.iter().filter(|s| !s.already_cut);
        quote.to_cut = Some(ToCut {
            sheets: left().count(),
            placed_parts: left().map(|s| s.placed_parts).sum(),
            total_pierces: left().map(|s| s.pierce_count).sum(),
            net_cut_length_mm: left().map(|s| s.net_cut_length_mm).sum(),
            estimated_cut_seconds: (quote.estimated_cut_seconds)
                .map(|_| left().filter_map(|s| s.estimated_cut_seconds).sum()),
            mark_length_mm: left().map(|s| s.mark_length_mm).sum(),
            estimated_mark_seconds: (quote.estimated_mark_seconds)
                .map(|_| left().filter_map(|s| s.estimated_mark_seconds).sum()),
        });
    }
    Ok(quote)
}

/// Quote an earlier layout of an order at the prices of the order `now`, for
/// `JobQuote::since`. Those by stock id are for the ids of `now`, and an id can
/// be a place in the list that another sheet had before. So an earlier sheet
/// takes a price only from the sheet that it certainly is, by size, name and use.
/// For any other, `earlier_costs` has to say it, by the earlier order's own ids.
#[cfg(feature = "search")]
pub fn for_earlier(
    request: &crate::project::Request,
    library: &crate::project::Library,
    layout: &Layout,
    now: (&crate::project::Request, &crate::project::Library),
    pricing: &Pricing,
    earlier_costs: &BTreeMap<String, f64>,
) -> Result<JobQuote> {
    use crate::project::RequestSheet;
    use nestbolt_validator::job::Stock;
    let stocks = request.job(library)?.0.stocks;
    for id in earlier_costs.keys() {
        ensure!(
            stocks.iter().any(|s| s.id == *id),
            "the earlier layout has no stock {id:?}; it has {}",
            Vec::from_iter(stocks.iter().map(|s| s.id.as_str())).join(", ")
        );
    }
    let stocks_now = now.0.job(now.1)?.0.stocks;
    let rows = Vec::from_iter(stocks.iter().zip(&request.sheets));
    let rows_now = Vec::from_iter(stocks_now.iter().zip(&now.0.sheets));
    // Either way round; a remnant has its outline's area.
    let size = |s: &Stock| {
        let outline = s.outline.iter().map(crate::curves::polygon_area).sum();
        let whole = s.width * s.height;
        let area = if s.outline.is_empty() { whole } else { outline };
        [s.width.min(s.height), s.width.max(s.height), area.sqrt()]
    };
    let same_size = |a: &Stock, b: &Stock| (0..3).all(|i| (size(a)[i] - size(b)[i]).abs() < 0.01);
    // What a sheet counts for in the new quote; None when that goes by its area.
    let cost = |s: &Stock| {
        let own = pricing.stock_costs.get(&s.id).copied();
        let none = pricing.material_cost_per_m2.is_none().then_some(0.0);
        own.or(pricing.sheet_cost).or(none)
    };
    // In the same list, the ids mean what they did.
    let same_list = rows.len() == rows_now.len()
        && (rows.iter().zip(&rows_now)).all(|((a, was), (b, is))| {
            let same = was.id == is.id && was.use_first == is.use_first && was.count == is.count;
            same && same_size(a, b)
        });
    let has_price = |s: &Stock| {
        let all = pricing.sheet_cost.or(pricing.material_cost_per_m2);
        all.is_some() || pricing.stock_costs.contains_key(&s.id)
    };
    let mut unpriced = vec![];
    let mut stock_costs = earlier_costs.clone();
    for (i, &(stock, was)) in rows.iter().enumerate() {
        if pricing.stock_costs.is_empty() || earlier_costs.contains_key(&stock.id) {
            continue;
        }
        if !layout.sheets.iter().any(|s| s.stock_id == stock.id) {
            // Counts for nothing, but a layout without a sheet then costs 0 and not an unknown price.
            stock_costs.insert(stock.id.clone(), 0.0);
            continue;
        }
        let named = |is: &RequestSheet| is.id.is_some() && is.id == was.id;
        let renamed = |is: &RequestSheet| is.id.is_some() && was.id.is_some() && is.id != was.id;
        let has_name = rows_now.iter().any(|(_, is)| named(is));
        let mut like = rows_now.clone();
        if same_list {
            like = vec![rows_now[i]];
        } else if has_name {
            // A leftover can have been measured again. Another sheet of a new size has a new price.
            like.retain(|(s, is)| {
                named(is) && (same_size(s, stock) || (was.use_first && is.use_first))
            });
        } else {
            like.retain(|(s, is)| {
                let same_use = is.use_first == was.use_first;
                same_size(s, stock) && !renamed(is) && same_use
            });
            if !was.use_first && was.count.is_none() {
                // As many as needed: no leftover, then or now.
                like.retain(|(_, is)| is.count.is_none());
            } else if !was.use_first && !like.iter().any(|(_, is)| is.count == was.count) {
                // Some sheets, or a leftover: only the count tells.
                like.clear();
            }
            if like.is_empty() && was.use_first {
                // The next leftover: what is free now was free then.
                like = rows_now.clone();
                like.retain(|(s, is)| is.use_first && !renamed(is) && cost(s) == Some(0.0));
            }
        }
        // The price of every sheet without its own is for a whole one, not for what may be a leftover,
        // and not when that sheet may be one that has a count and another price now.
        let whole = !was.use_first && was.count.is_none() && stock.outline.is_empty();
        let default = pricing.sheet_cost.is_some() || pricing.material_cost_per_m2.is_some();
        let counted = rows_now.iter().any(|(s, is)| {
            let same = same_size(s, stock) && !renamed(is) && !is.use_first;
            same && cost(s) != pricing.sheet_cost && cost(s) != Some(0.0)
        });
        let price = match like.first().map(|(s, _)| cost(s)) {
            Some(price) if like.iter().all(|(s, _)| cost(s) == price) => price,
            None if whole && default && !has_name && !counted => pricing.sheet_cost,
            first => anyhow::bail!(
                "these prices do not say what the {} × {} mm sheet of the earlier layout cost, as this order has {}: \
                 give it by its id there, as --since-stock-cost \"{id}=COST\", since_stock_costs {{{id:?}: COST}} \
                 or, in the npm package, the pricing of since",
                stock.width,
                stock.height,
                if first.is_none() {
                    "no sheet that is surely the same"
                } else {
                    "more than one like it, at different prices"
                },
                id = stock.id
            ),
        };
        stock_costs.extend(price.map(|price| (stock.id.clone(), price)));
        if like.iter().any(|(s, _)| !has_price(s)) {
            unpriced.push(&stock.id);
        }
    }
    let pricing = Pricing {
        stock_costs,
        ..pricing.clone()
    };
    let mut quote = for_request(request, library, layout, &pricing)?;
    if let Some(costs) = quote.costs.as_mut().filter(|_| !unpriced.is_empty()) {
        // They count for nothing here, as in the new quote, which is not a price of 0.
        costs.unpriced_sheets = unpriced_sheets(&quote.sheets, |s| unpriced.contains(&&s.stock_id));
    }
    Ok(quote)
}

impl JobQuote {
    /// Add what changed since `earlier`, a quote of the order as it was at the
    /// same prices: `for_earlier`.
    pub fn since(mut self, earlier: &Self) -> Self {
        let more = |a: usize, b: usize| a as i64 - b as i64;
        let seconds = |q: &Self| {
            let cut = q.estimated_cut_seconds?;
            Some(cut + q.estimated_mark_seconds.unwrap_or(0.0))
        };
        let cost = |of: fn(&CostBreakdown) -> f64| {
            Some(of(self.costs.as_ref()?) - of(earlier.costs.as_ref()?))
        };
        self.change = Some(Change {
            sheets: more(self.sheets_used, earlier.sheets_used),
            placed_parts: more(self.placed_parts, earlier.placed_parts),
            net_cut_length_mm: self.net_cut_length_mm - earlier.net_cut_length_mm,
            estimated_seconds: seconds(&self).zip(seconds(earlier)).map(|(a, b)| a - b),
            material_cost: cost(|c| c.net_material_cost),
            machine_cost: cost(|c| c.machine_cost),
            total_cost: cost(|c| c.total_cost),
        });
        if let Some(costs) = (earlier.costs.as_ref()).filter(|c| !c.unpriced_sheets.is_empty()) {
            self.warnings.push(format!(
                "Sheets of the earlier layout have no price, and the change in cost leaves them out: {}.",
                list_unpriced(&costs.unpriced_sheets)
            ));
        }
        self
    }

    /// RFC 4180 CSV summary with one row per sheet plus a TOTAL row.
    pub fn to_csv(&self) -> String {
        let mut out = String::from(
            "sheet_id,stock_id,width_mm,height_mm,placed_parts,pierces,gross_cut_mm,common_saved_mm,net_cut_mm,utilization_pct,offcut_area_mm2,est_cut_s,net_material_cost,machine_cost,setup_cost,total_cost,currency\n",
        );
        for s in &self.sheets {
            let _ = writeln!(
                out,
                "{},{},{:.2},{:.2},{},{},{:.2},{:.2},{:.2},{:.2},{:.1},{},{},,,,",
                csv_cell(&s.sheet_id),
                csv_cell(&s.stock_id),
                s.width_mm,
                s.height_mm,
                s.placed_parts,
                s.pierce_count,
                s.gross_cut_length_mm,
                s.common_line_saved_mm,
                s.net_cut_length_mm,
                s.utilization * 100.0,
                s.trailing_offcut_area_mm2,
                s.estimated_cut_seconds
                    .map_or_else(String::new, |v| format!("{v:.1}")),
                s.net_material_cost
                    .map_or_else(String::new, |v| format!("{v:.2}")),
            );
        }
        let cost = |field: fn(&CostBreakdown) -> f64| {
            self.costs
                .as_ref()
                .map_or_else(String::new, |c| format!("{:.2}", field(c)))
        };
        let _ = writeln!(
            out,
            "TOTAL,,0,0,{},{},{:.2},{:.2},{:.2},{:.2},{:.1},{},{},{},{},{},{}",
            self.placed_parts,
            self.total_pierces,
            self.gross_cut_length_mm,
            self.common_line_saved_mm,
            self.net_cut_length_mm,
            self.utilization * 100.0,
            self.trailing_offcut_area_mm2,
            self.estimated_cut_seconds
                .map_or_else(String::new, |v| format!("{v:.1}")),
            cost(|c| c.net_material_cost),
            cost(|c| c.machine_cost),
            cost(|c| c.setup_cost),
            cost(|c| c.total_cost),
            self.costs
                .as_ref()
                .map_or_else(String::new, |c| csv_cell(&c.currency)),
        );
        out
    }

    /// Clean Markdown summary suitable for shop job sheets, PRs or agent replies.
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# Nestbolt Job Quote: {}\n", self.job_name);
        let _ = writeln!(
            out,
            "- **Sheets used:** {} | **Placed parts:** {}/{} | **Utilization:** {:.1}%{}",
            self.sheets_used,
            self.placed_parts,
            self.requested_parts,
            100.0 * self.placed_area_mm2 / self.full_stock_area_mm2.max(f64::MIN_POSITIVE),
            if self.trailing_offcut_area_mm2 > 0.0 {
                format!(
                    " of the sheets, {:.1}% without the offcut {}",
                    self.utilization * 100.0,
                    if self.offcut_behind_line {
                        "behind the offcut line"
                    } else {
                        "above the last parts"
                    }
                )
            } else {
                String::new()
            }
        );
        let _ = writeln!(
            out,
            "- **Cut length:** {:.2} m net ({:.2} m gross, {:.2} m saved via common-line) | **Pierces:** {} ({} outer, {} holes, {} open)",
            self.net_cut_length_mm / 1000.0,
            self.gross_cut_length_mm / 1000.0,
            self.common_line_saved_mm / 1000.0,
            self.total_pierces,
            self.outer_contours,
            self.hole_contours,
            self.open_contours
        );
        if let Some(work) = self.skeleton_cuts.filter(|work| work.cuts > 0) {
            let _ = writeln!(
                out,
                "- **Skeleton cuts, counted above:** {} cut{}, {:.2} m",
                work.cuts,
                if work.cuts == 1 { "" } else { "s" },
                work.length_mm / 1000.0
            );
        }
        if self.mark_length_mm > 0.0 {
            let _ = writeln!(
                out,
                "- **Score and engraving lines:** {:.2} m, {}",
                self.mark_length_mm / 1000.0,
                match self.estimated_mark_seconds {
                    Some(s) => format!("{:.1} min", s / 60.0),
                    None => "not in the time or the cost: give mark_speed_mm_per_min".into(),
                }
            );
            if let (Some(cut), Some(mark), false) = (
                self.estimated_cut_seconds,
                self.estimated_mark_seconds,
                self.cut_uncounted,
            ) {
                let _ = writeln!(
                    out,
                    "- **Machine time, both together:** {:.1} min",
                    (cut + mark) / 60.0
                );
            }
        }
        if let Some(change) = &self.change {
            let mut text = format!(
                "- **Change since the earlier layout:** {:+} sheets, {:+} parts",
                change.sheets, change.placed_parts
            );
            if let Some(seconds) = change.estimated_seconds.filter(|_| !self.cut_uncounted) {
                let _ = write!(text, ", {:+.1} min", seconds / 60.0);
            }
            if let (Some(cost), Some(costs)) = (change.total_cost, &self.costs) {
                let _ = write!(text, ", {} {cost:+.2}", costs.currency);
            }
            let _ = writeln!(out, "{text}");
        }
        if let Some(left) = &self.to_cut {
            let time = (left.estimated_cut_seconds)
                .filter(|_| !self.cut_uncounted)
                .map(|s| s + left.estimated_mark_seconds.unwrap_or(0.0));
            let _ = writeln!(
                out,
                "- **Still to cut:** {} {}, {:.2} m net, {} pierces{}. The other figures include the sheets already cut.",
                left.sheets,
                if left.sheets == 1 { "sheet" } else { "sheets" },
                left.net_cut_length_mm / 1000.0,
                left.total_pierces,
                time.map_or_else(String::new, |s| format!(", {:.1} min", s / 60.0))
            );
        }
        if self.trailing_offcut_area_mm2 > 0.0 {
            let _ = writeln!(
                out,
                "- **{}:** {:.0} cm² ({:.1}% of full stock)",
                if self.offcut_behind_line {
                    "Offcut behind the offcut line"
                } else {
                    "Reusable trailing offcut"
                },
                self.trailing_offcut_area_mm2 / 100.0,
                if self.full_stock_area_mm2 > 0.0 {
                    100.0 * self.trailing_offcut_area_mm2 / self.full_stock_area_mm2
                } else {
                    0.0
                }
            );
        }
        if let Some(secs) = self.estimated_cut_seconds {
            let _ = writeln!(
                out,
                "- **Estimated cutting time:** {:.1} min ({:.0} s){}",
                secs / 60.0,
                secs,
                if self.cut_uncounted {
                    ", the pierces alone"
                } else {
                    ""
                }
            );
        }
        if let Some(c) = &self.costs {
            let _ = writeln!(
                out,
                "- **Total cost:** {} {:.2} (material {:.2} − offcut credit {:.2} + machine {:.2} + setup {:.2}){}",
                c.currency,
                c.total_cost,
                c.gross_material_cost,
                c.offcut_credit,
                c.machine_cost,
                c.setup_cost,
                c.cost_per_part
                    .map_or_else(String::new, |p| format!(" · {} {:.2}/part", c.currency, p)),
            );
        }
        for warning in &self.warnings {
            let _ = writeln!(out, "- **Warning:** {warning}");
        }
        if let Some(costs) = self.costs.as_ref().filter(|c| c.parts.len() > 1) {
            let _ = writeln!(
                out,
                "\n| Part, setup included | Copies | Each ({0}) | All ({0}) |",
                costs.currency
            );
            out.push_str("| --- | ---: | ---: | ---: |\n");
            for p in &costs.parts {
                let name = p.label.as_ref().map(|l| format!("{l} ({})", p.part_id));
                let _ = writeln!(
                    out,
                    "| {} | {} | {:.2} | {:.2} |",
                    name.as_ref().unwrap_or(&p.part_id).replace('|', "/"),
                    p.copies,
                    p.cost_each,
                    p.cost_each * p.copies as f64
                );
            }
        }
        out.push_str("\n| Sheet | Stock | Parts | Pierces | Net cut (m) | Utilization |\n");
        out.push_str("| --- | --- | ---: | ---: | ---: | ---: |\n");
        for s in &self.sheets {
            let _ = writeln!(
                out,
                "| {}{} | {} ({:.0}×{:.0} mm) | {} | {} | {:.2} | {:.1}% |",
                s.sheet_id,
                if s.already_cut { " (already cut)" } else { "" },
                s.stock_id,
                s.width_mm,
                s.height_mm,
                s.placed_parts,
                s.pierce_count,
                s.net_cut_length_mm / 1000.0,
                s.utilization * 100.0
            );
        }
        out
    }
}

fn csv_cell(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curves::{Contour, Segment};
    use nestbolt_validator::{
        RigidTransform, Units,
        job::{Margins, Mode, Part, Placement, Rotations, Sheet, Stock, rectangle},
    };
    use std::f64::consts::TAU;

    #[test]
    fn quote_computes_exact_curve_lengths_common_line_deduction_and_cost_breakdown() {
        let mut poly = rectangle(0.0, 0.0, 100.0, 50.0);
        // Add a circular hole approximated in polygon, exact circle in Outline.
        poly.holes
            .push(vec![[30.0, 15.0], [50.0, 15.0], [50.0, 35.0], [30.0, 35.0]]);
        let job = Job {
            version: 1,
            name: "quote-job".into(),
            units: Units::Mm,
            parts: vec![Part {
                id: "plate".into(),
                quantity: 2,
                geometry: vec![poly],
                rotations: Rotations::List { degrees: vec![0.0] },
                allow_mirror: false,
                priority: 1.0,
            }],
            stocks: vec![Stock {
                id: "ply".into(),
                width: 400.0,
                height: 200.0,
                count: None,
                margins: Margins {
                    left: 5.0,
                    right: 5.0,
                    bottom: 5.0,
                    top: 5.0,
                },
                outline: vec![],
                defects: vec![],
            }],
            clearance: 1.0,
            edge_clearance: 1.0,
            mode: Mode::All,
        };
        let layout = Layout {
            version: 1,
            units: Units::Mm,
            sheets: vec![Sheet {
                id: "sheet-0".into(),
                stock_id: "ply".into(),
            }],
            placements: vec![
                Placement {
                    part_id: "plate".into(),
                    copy_index: 0,
                    sheet_id: "sheet-0".into(),
                    transform: RigidTransform {
                        translation: [10.0, 10.0],
                        rotation_radians: 0.0,
                        mirrored: false,
                    },
                },
                Placement {
                    part_id: "plate".into(),
                    copy_index: 1,
                    sheet_id: "sheet-0".into(),
                    transform: RigidTransform {
                        translation: [120.0, 10.0],
                        rotation_radians: 0.0,
                        mirrored: false,
                    },
                },
            ],
        };
        let mut curves = HashMap::new();
        curves.insert(
            "plate".into(),
            Outline {
                outer: Contour {
                    start: [0.0, 0.0],
                    segments: vec![
                        Segment::Line { to: [100.0, 0.0] },
                        Segment::Line { to: [100.0, 50.0] },
                        Segment::Line { to: [0.0, 50.0] },
                        Segment::Line { to: [0.0, 0.0] },
                    ],
                },
                holes: vec![Contour {
                    start: [50.0, 25.0],
                    segments: vec![Segment::Arc {
                        center: [40.0, 25.0],
                        radii: [10.0, 10.0],
                        rotation: 0.0,
                        start: 0.0,
                        sweep: TAU,
                    }],
                }],
                artwork: None,
            },
        );
        let mut common_saved = HashMap::new();
        common_saved.insert("sheet-0".into(), 50.0);
        let pricing = Pricing {
            sheet_cost: Some(20.0),
            credit_offcut: true,
            cut_speed_mm_per_min: Some(1200.0),
            pierce_seconds: 1.5,
            machine_rate_per_hour: Some(60.0),
            setup_cost: 10.0,
            currency: Some("USD".into()),
            ..Pricing::default()
        };
        let q = compute(&job, &layout, &curves, Some(&common_saved), &pricing).unwrap();
        let expected_gross = 2.0 * (300.0 + 10.0 * TAU);
        assert!((q.gross_cut_length_mm - expected_gross).abs() < 1e-6);
        assert_eq!(q.common_line_saved_mm, 50.0);
        assert!((q.net_cut_length_mm - (expected_gross - 50.0)).abs() < 1e-6);
        assert_eq!(q.total_pierces, 4);
        assert_eq!(q.outer_contours, 2);
        assert_eq!(q.hole_contours, 2);
        let expected_secs = ((expected_gross - 50.0) / 1200.0) * 60.0 + 4.0 * 1.5;
        assert!((q.estimated_cut_seconds.unwrap() - expected_secs).abs() < 1e-6);
        let costs = q.costs.as_ref().unwrap();
        assert_eq!(costs.gross_material_cost, 20.0);
        assert!(costs.offcut_credit > 10.0 && costs.offcut_credit < 15.0);
        assert!((costs.machine_cost - (expected_secs / 3600.0) * 60.0).abs() < 1e-6);
        assert_eq!(costs.setup_cost, 10.0);
        assert!((costs.cost_per_part.unwrap() - costs.total_cost / 2.0).abs() < 1e-9);
        let csv = q.to_csv();
        assert_eq!(
            csv.lines().last().unwrap().split(',').nth(12).unwrap(),
            format!("{:.2}", costs.net_material_cost)
        );
        let dwell_only = compute(
            &job,
            &layout,
            &curves,
            None,
            &Pricing {
                pierce_seconds: 1.5,
                machine_rate_per_hour: Some(60.0),
                ..Pricing::default()
            },
        )
        .unwrap();
        assert_eq!(dwell_only.estimated_cut_seconds, Some(6.0));
        assert_eq!(dwell_only.costs.unwrap().machine_cost, 0.1);
        assert!(q.to_markdown().contains("# Nestbolt Job Quote: quote-job"));
    }

    #[test]
    fn quote_rejects_negative_or_zero_pricing_values() {
        let bad = Pricing {
            cut_speed_mm_per_min: Some(0.0),
            ..Pricing::default()
        };
        assert!(bad.validate().is_err());
        let bad_cost = Pricing {
            sheet_cost: Some(-5.0),
            ..Pricing::default()
        };
        assert!(bad_cost.validate().is_err());
    }
}
