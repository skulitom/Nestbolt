//! Rigid per-sheet translations of a completed packing.
use super::*;
use crate::{
    lead_in::{LayoutPlan, source::Sources},
    sheets::SheetResult,
};
use nestbolt_validator::{
    Footprint, Polygon,
    job::{Layout, Metrics},
};
use std::collections::hash_map::Entry;

const GUARD_MM: f64 = 1e-5;
// With leads, the box includes the found lead bounds and the validator's flattened
// source curves. The guard covers the 1e-6 mm grid and the 1e-4 mm round-join
// rebuild of the leads (up to 9.9e-5 mm measured at kerfs of 0.15 and 1.0 mm).
const LEAD_GUARD_MM: f64 = 2e-4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PlacementAnchor {
    #[default]
    None,
    BottomLeft,
    BottomRight,
}

impl PlacementAnchor {
    pub(super) fn is_none(&self) -> bool {
        *self == Self::None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AnchorReason {
    AlreadyAnchored,
    NotPlainStock,
    RevertedReport,
    RevertedMaterial,
    RevertedLeads,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AnchorMove {
    pub sheet_id: String,
    pub moved: bool,
    pub dx_mm: f64,
    pub dy_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<AnchorReason>,
}

impl AnchorMove {
    fn stay(&mut self, reason: AnchorReason) {
        self.moved = false;
        self.dx_mm = 0.0;
        self.dy_mm = 0.0;
        self.reason = Some(reason);
    }
}

fn include_bounds<'a>(boxes: &mut HashMap<&'a str, [f64; 4]>, sheet: &'a str, b: [f64; 4]) {
    boxes
        .entry(sheet)
        .and_modify(|a| {
            a[0] = a[0].min(b[0]);
            a[1] = a[1].min(b[1]);
            a[2] = a[2].max(b[2]);
            a[3] = a[3].max(b[3]);
        })
        .or_insert(b);
}

fn include_source_bounds<'a>(
    boxes: &mut HashMap<&'a str, [f64; 4]>,
    job: &Job,
    layout: &'a Layout,
    sources: &Sources,
) -> Result<()> {
    let mut by_part = HashMap::new();
    // The found report already ran the validator's conversion on these contours and transforms.
    for p in &layout.placements {
        let polygons = match by_part.entry(p.part_id.as_str()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let source = sources
                    .get(&p.part_id)
                    .context("placed part has no lead source")?
                    .independent(&p.part_id);
                let mut polygons = Vec::new();
                for component in source.components.iter().chain(&source.extra_material) {
                    polygons.push(Polygon {
                        outer: component.outer.flatten_mm(job.units)?,
                        holes: vec![],
                    });
                }
                entry.insert(polygons)
            }
        };
        let mut transform = p.transform;
        transform.translation = transform.translation.map(|v| v * job.units.to_mm());
        for polygon in polygons.iter() {
            let body = Footprint::new(polygon, Units::Mm, transform)?;
            include_bounds(boxes, &p.sheet_id, body.bounds());
        }
    }
    Ok(())
}

fn sheet_moves(
    job: &Job,
    layout: &Layout,
    anchor: PlacementAnchor,
    guard: f64,
    leads: Option<(&LayoutPlan, &Sources)>,
) -> Result<Vec<AnchorMove>> {
    let mut boxes = HashMap::new();
    if let Some((leads, sources)) = leads {
        for part in &leads.parts {
            include_bounds(&mut boxes, &part.sheet_id, part.bounds_mm);
        }
        // A box that cannot be measured leaves every sheet as found, never fails the nest.
        if include_source_bounds(&mut boxes, job, layout, sources).is_err() {
            return Ok(layout
                .sheets
                .iter()
                .map(|s| AnchorMove {
                    sheet_id: s.id.clone(),
                    moved: false,
                    dx_mm: 0.0,
                    dy_mm: 0.0,
                    reason: Some(AnchorReason::RevertedReport),
                })
                .collect());
        }
    } else {
        let parts: HashMap<_, _> = job.parts.iter().map(|p| (&p.id, p)).collect();
        for p in &layout.placements {
            let part = parts.get(&p.part_id).context("unknown placed part")?;
            let body = Footprint::from_polygons(&part.geometry, job.units, p.transform)?;
            include_bounds(&mut boxes, &p.sheet_id, body.bounds());
        }
    }
    let stocks: HashMap<_, _> = job.stocks.iter().map(|s| (&s.id, s)).collect();
    let mm = job.units.to_mm();
    let edge = job.edge_clearance * mm;
    let mut moves = Vec::with_capacity(layout.sheets.len());
    for sheet in &layout.sheets {
        let stock = stocks
            .get(&sheet.stock_id)
            .context("unknown placed stock")?;
        let mut movement = AnchorMove {
            sheet_id: sheet.id.clone(),
            moved: false,
            dx_mm: 0.0,
            dy_mm: 0.0,
            reason: Some(AnchorReason::AlreadyAnchored),
        };
        if !stock.defects.is_empty() || !stock.outline.is_empty() {
            movement.reason = Some(AnchorReason::NotPlainStock);
        } else if let Some(&[x0, y0, x1, y1]) = boxes.get(sheet.id.as_str()) {
            let left = stock.margins.left * mm + edge;
            let right = (stock.width - stock.margins.right) * mm - edge;
            let bottom = stock.margins.bottom * mm + edge;
            let top = (stock.height - stock.margins.top) * mm - edge;
            if x1 - x0 + 2.0 * guard <= right - left {
                movement.dx_mm = match anchor {
                    PlacementAnchor::BottomLeft => (left + guard - x0).min(0.0),
                    PlacementAnchor::BottomRight => (right - guard - x1).max(0.0),
                    PlacementAnchor::None => unreachable!("anchor is off"),
                };
            }
            if y1 - y0 + 2.0 * guard <= top - bottom {
                movement.dy_mm = (bottom + guard - y0).min(0.0);
            }
            if movement.dx_mm != 0.0 || movement.dy_mm != 0.0 {
                movement.moved = true;
                movement.reason = None;
            }
        }
        moves.push(movement);
    }
    Ok(moves)
}

fn translate(layout: &mut Layout, moves: &[AnchorMove]) {
    let by_sheet: HashMap<_, _> = moves
        .iter()
        .filter(|m| m.moved)
        .map(|m| (&m.sheet_id, m))
        .collect();
    let mm = layout.units.to_mm();
    for p in &mut layout.placements {
        if let Some(m) = by_sheet.get(&p.sheet_id) {
            p.transform.translation[0] += m.dx_mm / mm;
            p.transform.translation[1] += m.dy_mm / mm;
        }
    }
}

pub(super) fn preview(
    job: &Job,
    mut layout: Layout,
    anchor: PlacementAnchor,
    with_leads: bool,
) -> Result<Layout> {
    let guard = if with_leads { LEAD_GUARD_MM } else { GUARD_MM };
    let moves = sheet_moves(job, &layout, anchor, guard, None)?;
    translate(&mut layout, &moves);
    Ok(layout)
}

fn checked(
    report: Result<CuttingReport>,
    baseline: &Metrics,
) -> std::result::Result<CuttingReport, AnchorReason> {
    let report = report.map_err(|_| AnchorReason::RevertedReport)?;
    let metrics = report
        .validation
        .metrics
        .as_ref()
        .ok_or(AnchorReason::RevertedReport)?;
    if !report.validation.valid || report.lead_in.as_ref().is_some_and(|p| !p.validation.valid) {
        return Err(AnchorReason::RevertedReport);
    }
    if metrics.material_area > baseline.material_area || metrics.sheets_used > baseline.sheets_used
    {
        return Err(AnchorReason::RevertedMaterial);
    }
    Ok(report)
}

#[derive(Default)]
struct LeadCounts {
    shortened: usize,
    flags: usize,
}

fn lead_counts(plan: &LayoutPlan) -> HashMap<&str, LeadCounts> {
    let mut counts = HashMap::new();
    for p in &plan.parts {
        let sheet: &mut LeadCounts = counts.entry(p.sheet_id.as_str()).or_default();
        sheet.shortened += p.plan.reservations.iter().filter(|r| r.shortened).count();
        sheet.flags += p.plan.flags.len();
    }
    counts
}

fn worse_leads<'a>(found: &HashMap<&str, LeadCounts>, report: &'a CuttingReport) -> Vec<&'a str> {
    lead_counts(
        report
            .lead_in
            .as_ref()
            .expect("lead job has a final lead plan"),
    )
    .into_iter()
    .filter_map(|(id, counts)| {
        let before = &found[id];
        (counts.shortened > before.shortened || counts.flags > before.flags).then_some(id)
    })
    .collect()
}

fn try_moves(
    layout: &Layout,
    moves: &mut [AnchorMove],
    baseline: &Metrics,
    found_leads: Option<&LayoutPlan>,
    report: &mut impl FnMut(&Layout) -> Result<CuttingReport>,
) -> std::result::Result<(Layout, CuttingReport), AnchorReason> {
    let mut candidate = layout.clone();
    translate(&mut candidate, moves);
    let mut candidate_report = checked(report(&candidate), baseline)?;
    if let Some(plan) = found_leads {
        let counts = lead_counts(plan);
        let worse = worse_leads(&counts, &candidate_report);
        if !worse.is_empty() {
            let worse: std::collections::HashSet<_> = worse.into_iter().collect();
            for m in moves
                .iter_mut()
                .filter(|m| m.moved && worse.contains(m.sheet_id.as_str()))
            {
                m.stay(AnchorReason::RevertedLeads);
            }
            // Every move was reverted: the found layout and report already stand.
            if !moves.iter().any(|m| m.moved) {
                return Err(AnchorReason::RevertedLeads);
            }
            // Rebuild from the original transforms so reverted sheets are bit-identical.
            candidate = layout.clone();
            translate(&mut candidate, moves);
            candidate_report = checked(report(&candidate), baseline)?;
            if !worse_leads(&counts, &candidate_report).is_empty() {
                return Err(AnchorReason::RevertedLeads);
            }
        }
    }
    Ok((candidate, candidate_report))
}

pub(super) fn finish(
    job: &Job,
    mut result: SheetResult,
    anchor: PlacementAnchor,
    leads: Option<&Sources>,
    mut report: impl FnMut(&Layout) -> Result<CuttingReport>,
) -> Result<(SheetResult, CuttingReport)> {
    let found = leads.map(|_| report(&result.layout)).transpose()?;
    if let Some(found) = &found {
        ensure!(
            found.validation.valid,
            "final layout failed independent validation"
        );
    }
    let found_leads = found.as_ref().and_then(|r| r.lead_in.as_ref());
    let guard = if leads.is_some() {
        LEAD_GUARD_MM
    } else {
        GUARD_MM
    };
    let mut moves = sheet_moves(job, &result.layout, anchor, guard, found_leads.zip(leads))?;
    let mut accepted = None;
    if moves.iter().any(|m| m.moved) {
        let baseline = found
            .as_ref()
            .map_or(&result.validation, |r| &r.validation)
            .metrics
            .as_ref()
            .context("missing found material metrics")?;
        match try_moves(
            &result.layout,
            &mut moves,
            baseline,
            found_leads,
            &mut report,
        ) {
            Ok((layout, checked)) => {
                result.layout = layout;
                accepted = Some(checked);
            }
            Err(reason) => {
                for m in moves.iter_mut().filter(|m| m.moved) {
                    m.stay(reason);
                }
            }
        }
    }
    let mut report = match accepted.or(found) {
        Some(report) => report,
        None => report(&result.layout)?,
    };
    ensure!(
        report.validation.valid,
        "final layout failed independent validation"
    );
    if let Some(sheets) = &report.common_line {
        result.riders = sheets.iter().map(|s| s.parts_in_holes).sum();
    }
    if moves.iter().any(|m| m.moved) {
        result.validation = report.validation.clone();
    } else {
        result.validation.metrics = report.validation.metrics.clone();
    }
    report.placement_anchor = Some(moves);
    Ok((result, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        clock::Timing,
        sheets::{self, Options},
    };
    use nestbolt_validator::{
        RigidTransform,
        job::{Placement, validate},
    };
    use serde_json::{Value, json, to_value};

    const CORNERS: [PlacementAnchor; 2] =
        [PlacementAnchor::BottomLeft, PlacementAnchor::BottomRight];

    fn svg(shapes: &str) -> Library {
        svg_with_tolerance(shapes, ImportOptions::default().tolerance)
    }

    fn svg_with_tolerance(shapes: &str, tolerance: f64) -> Library {
        let text = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">{shapes}</svg>"#
        );
        Library::import(
            &[("part.svg".into(), text)],
            &ImportOptions {
                tolerance,
                ..Default::default()
            },
        )
        .unwrap()
    }

    fn square() -> Library {
        svg(r#"<rect width="10" height="10"/>"#)
    }

    fn request(value: Value) -> Request {
        serde_json::from_value(value).unwrap()
    }

    fn options(seed: u64) -> Options {
        Options {
            timing: Timing::Work,
            seconds: 0.5,
            time_limit: Some(30.0),
            seed,
            ..Default::default()
        }
    }

    fn run(prepared: &PreparedRequest, seed: u64) -> (SheetResult, CuttingReport) {
        let (result, report) = prepared.optimize(options(seed), |_, _| {}).unwrap();
        assert!(result.repeatable);
        let validation = validate(&prepared.job, &result.layout).unwrap();
        assert!(validation.valid, "{:?}", validation.violations);
        assert!(report.validation.valid);
        let rebuilt = prepared.report(&result.layout).unwrap();
        assert_eq!(
            to_value(&report.validation).unwrap(),
            to_value(&rebuilt.validation).unwrap()
        );
        (result, report)
    }

    fn metrics(report: &CuttingReport) -> &Metrics {
        report.validation.metrics.as_ref().unwrap()
    }

    fn assert_rigid(found: &Layout, result: &SheetResult, report: &CuttingReport) {
        let moves = report.placement_anchor.as_ref().unwrap();
        assert_eq!(moves.len(), found.sheets.len());
        assert_eq!(
            to_value(&found.sheets).unwrap(),
            to_value(&result.layout.sheets).unwrap()
        );
        assert_eq!(found.placements.len(), result.layout.placements.len());
        for (sheet, m) in found.sheets.iter().zip(moves) {
            assert_eq!(m.sheet_id, sheet.id);
            assert_eq!(m.moved, m.reason.is_none());
            assert_eq!(m.moved, m.dx_mm != 0.0 || m.dy_mm != 0.0);
        }
        // Matching by index checks copy order as well as a single offset for all pairs.
        for (old, new) in found.placements.iter().zip(&result.layout.placements) {
            let m = moves.iter().find(|m| m.sheet_id == old.sheet_id).unwrap();
            let mut expected = old.clone();
            expected.transform.translation[0] += m.dx_mm;
            expected.transform.translation[1] += m.dy_mm;
            assert_eq!(to_value(expected).unwrap(), to_value(new).unwrap());
        }
    }

    fn bounds(job: &Job, p: &Placement) -> [f64; 4] {
        let part = job.parts.iter().find(|part| part.id == p.part_id).unwrap();
        Footprint::from_polygons(&part.geometry, job.units, p.transform)
            .unwrap()
            .bounds()
    }

    // Put a known, independently checked packing in the search result used by the report seam.
    fn place_at(job: &Job, p: &mut Placement, x: f64, y: f64) {
        let [left, bottom, ..] = bounds(job, p);
        p.transform.translation[0] += x - left;
        p.transform.translation[1] += y - bottom;
    }

    fn check_found(prepared: &PreparedRequest, found: &mut SheetResult) {
        found.validation = validate(&prepared.job, &found.layout).unwrap();
        assert!(found.validation.valid, "{:?}", found.validation.violations);
    }

    #[test]
    fn absent_matches_search_and_anchored_runs_preserve_every_offset() {
        let lib = square();
        let mut req = request(json!({
            "parts":[{"id":"part-1","quantity":3,"rotations":{"kind":"free"},"allow_mirror":true}],
            "sheets":[{"width_mm":110,"height_mm":83,"margins_mm":{"left":2,"right":3,"bottom":4,"top":5},"outline_tolerance_mm":0.04}],
            "spacing_mm":1.2,"edge_spacing_mm":0.7
        }));
        let prep = req.prepare(&lib).unwrap();
        let raw = sheets::optimize(&prep.job, options(4), |_, _| {}).unwrap();
        let (found, original) = run(&prep, 4);
        assert_eq!(
            to_value(&found.layout).unwrap(),
            to_value(&raw.layout).unwrap()
        );
        assert_eq!(
            raw.validation.metrics.unwrap().material_area,
            metrics(&original).material_area
        );
        assert!(
            to_value(&original)
                .unwrap()
                .get("placement_anchor")
                .is_none()
        );
        for corner in CORNERS {
            req.placement_anchor = corner;
            let (result, report) = run(&req.prepare(&lib).unwrap(), 4);
            assert_rigid(&found.layout, &result, &report);
            assert!(metrics(&report).material_area <= metrics(&original).material_area);
            assert_eq!(
                to_value(result.counts).unwrap(),
                to_value(found.counts).unwrap()
            );
        }
    }

    #[test]
    fn known_mirrored_multipart_packing_lands_at_both_guarded_targets() {
        // Multi-component library parts retain their original LightBurn group.
        let drawing = r#"<LightBurnProject AppVersion="2.1.01" FormatVersion="1">
          <CutSetting type="Cut"><index Value="0"/></CutSetting>
          <Shape Type="Group"><XForm>1 0 0 1 0 0</XForm><Children>
          <Shape Type="Rect" CutIndex="0" W="12" H="5"><XForm>1 0 0 1 6 3</XForm></Shape>
          <Shape Type="Rect" CutIndex="0" W="4" H="3"><XForm>1 0 0 1 20 6</XForm></Shape>
          </Children></Shape></LightBurnProject>"#;
        let lib = Library::import(
            &[("group.lbrn2".into(), drawing.into())],
            &ImportOptions::default(),
        )
        .unwrap();
        let prep = request(json!({
            "parts":[{"id":"group-unit-1","quantity":2,"rotations":{"kind":"free"},"allow_mirror":true}],
            "sheets":[{"width_mm":130,"height_mm":100,"margins_mm":{"left":2,"right":7,"bottom":5,"top":11},"outline_tolerance_mm":0.08}],
            "edge_spacing_mm":1.5
        })).prepare(&lib).unwrap();
        assert!(prep.job.parts[0].geometry.len() >= 2);
        for corner in CORNERS {
            let (mut found, _) = run(&prep, 1);
            for (i, p) in found.layout.placements.iter_mut().enumerate() {
                p.transform = RigidTransform {
                    rotation_radians: 0.37,
                    mirrored: i == 0,
                    ..Default::default()
                };
                place_at(&prep.job, p, 24.0 + 40.0 * i as f64, 30.0 + 5.0 * i as f64);
            }
            check_found(&prep, &mut found);
            let old = found.layout.clone();
            let material = found.validation.metrics.as_ref().unwrap().material_area;
            let (result, report) =
                finish(&prep.job, found, corner, None, |l| prep.report(l)).unwrap();
            assert!(validate(&prep.job, &result.layout).unwrap().valid);
            assert_rigid(&old, &result, &report);
            assert!(metrics(&report).material_area <= material);
            let boxes: Vec<_> = result
                .layout
                .placements
                .iter()
                .map(|p| bounds(&prep.job, p))
                .collect();
            let edge = 1.5 + lib.tolerance + 0.08;
            let bottom = boxes.iter().map(|b| b[1]).reduce(f64::min).unwrap();
            assert!((bottom - (5.0 + edge + GUARD_MM)).abs() < 1e-6);
            let (edge_x, target) = if corner == PlacementAnchor::BottomLeft {
                (
                    boxes.iter().map(|b| b[0]).reduce(f64::min).unwrap(),
                    2.0 + edge + GUARD_MM,
                )
            } else {
                (
                    boxes.iter().map(|b| b[2]).reduce(f64::max).unwrap(),
                    130.0 - 7.0 - edge - GUARD_MM,
                )
            };
            assert!((edge_x - target).abs() < 1e-6, "{edge_x} vs {target}");
        }
    }

    #[test]
    fn narrow_sheet_clamps_x_with_either_constructor_and_anchor() {
        let tight = square();
        let fine = svg_with_tolerance(r#"<rect width="10" height="10"/>"#, 0.001);
        // With 0.005 mm required on each side, neither the exact fit nor
        // the extra 0.000007 mm leaves room for the anchor's guard.
        for (lib, width) in [(&tight, 10.01), (&tight, 10.010007), (&fine, 10.010007)] {
            for quick in [false, true] {
                let mut req = request(
                    json!({"sheets":[{"width_mm":width,"height_mm":30}],"quick_start":quick}),
                );
                let (found, original) = run(&req.prepare(lib).unwrap(), 0);
                for corner in CORNERS {
                    req.placement_anchor = corner;
                    let (result, report) = run(&req.prepare(lib).unwrap(), 0);
                    if lib.tolerance == tight.tolerance {
                        assert_eq!(report.placement_anchor.as_ref().unwrap()[0].dx_mm, 0.0);
                    }
                    assert_rigid(&found.layout, &result, &report);
                    assert!(metrics(&report).material_area <= metrics(&original).material_area);
                }
            }
        }
        // A sheet 0.001 mm narrower than the required width still fails.
        for quick in [false, true] {
            let mut req =
                request(json!({"sheets":[{"width_mm":10.009,"height_mm":30}],"quick_start":quick}));
            for corner in [PlacementAnchor::None, CORNERS[0], CORNERS[1]] {
                req.placement_anchor = corner;
                let err = req
                    .prepare(&tight)
                    .unwrap()
                    .optimize(options(0), |_, _| {})
                    .unwrap_err();
                assert!(err.to_string().contains("does not fit any sheet"), "{err}");
            }
        }
    }

    #[test]
    fn exact_width_and_nearer_than_guard_use_one_report() {
        let lib = square();
        let prep = request(json!({"sheets":[{"width_mm":30,"height_mm":30}]}))
            .prepare(&lib)
            .unwrap();
        for y in [lib.tolerance, 5.0] {
            let (mut found, _) = run(&prep, 1);
            let mut job = prep.job.clone();
            job.stocks[0].width = 10.0 + 2.0 * job.edge_clearance;
            found.layout.placements[0].transform = RigidTransform::default();
            place_at(&job, &mut found.layout.placements[0], job.edge_clearance, y);
            found.validation = validate(&job, &found.layout).unwrap();
            assert!(found.validation.valid);
            let mut calls = 0;
            let (result, report) = finish(&job, found, CORNERS[1], None, |l| {
                calls += 1;
                let mut report = prep.report(l)?;
                report.validation = validate(&job, l)?;
                Ok(report)
            })
            .unwrap();
            assert_eq!(calls, 1);
            let m = &report.placement_anchor.unwrap()[0];
            assert_eq!(m.dx_mm, 0.0);
            assert_eq!(
                m.reason,
                (y == lib.tolerance).then_some(AnchorReason::AlreadyAnchored)
            );
            assert!(validate(&job, &result.layout).unwrap().valid);
        }
    }

    #[test]
    fn a_box_nearer_than_the_guard_never_moves_inward() {
        let lib = square();
        let prep = request(json!({"sheets":[{"width_mm":30,"height_mm":30}]}))
            .prepare(&lib)
            .unwrap();
        let e = prep.job.edge_clearance;
        for corner in CORNERS {
            let (mut found, _) = run(&prep, 1);
            let p = &mut found.layout.placements[0];
            p.transform = RigidTransform::default();
            let [x0, _, x1, _] = bounds(&prep.job, p);
            // Half a guard from the chosen side and from the bottom.
            let x = if corner == PlacementAnchor::BottomLeft {
                e + GUARD_MM / 2.0
            } else {
                30.0 - e - GUARD_MM / 2.0 - (x1 - x0)
            };
            place_at(&prep.job, p, x, e + GUARD_MM / 2.0);
            check_found(&prep, &mut found);
            let old = found.layout.clone();
            let mut calls = 0;
            let (result, report) = finish(&prep.job, found, corner, None, |l| {
                calls += 1;
                prep.report(l)
            })
            .unwrap();
            assert_eq!(calls, 1);
            let m = &report.placement_anchor.as_ref().unwrap()[0];
            assert_eq!((m.dx_mm, m.dy_mm), (0.0, 0.0));
            assert_eq!(m.reason, Some(AnchorReason::AlreadyAnchored));
            assert_eq!(to_value(&result.layout).unwrap(), to_value(&old).unwrap());
        }
    }

    #[test]
    fn lead_guard_covers_the_lead_rebuild_tolerance() {
        // report() rebuilds each lead with round joins approximated to
        // ENVELOPE_TOLERANCE_MM; the lead guard must stay at least twice that.
        const {
            assert!(LEAD_GUARD_MM >= 2.0 * nestbolt_validator::leads::ENVELOPE_TOLERANCE_MM);
            assert!(LEAD_GUARD_MM > GUARD_MM);
        }
    }

    fn lead_angles(kerf: f64) {
        let lib = square();
        for angle in [90.0_f64, 180.0, 270.0] {
            let mut req = request(json!({"lead_in":{"kerf_mm":kerf},"edge_spacing_mm":1,
                "parts":[{"id":"part-1","rotations":{"kind":"list","degrees":[angle]}}],
                "sheets":[{"width_mm":70,"height_mm":40}]}));
            let (found, original) = run(&req.prepare(&lib).unwrap(), 0);
            let old_plan = original.lead_in.as_ref().unwrap();
            assert_eq!(old_plan.parts.len(), 1);
            assert!(
                (found.layout.placements[0].transform.rotation_radians.cos()
                    - angle.to_radians().cos())
                .abs()
                    < 1e-6
            );
            for corner in CORNERS {
                req.placement_anchor = corner;
                let (result, report) = run(&req.prepare(&lib).unwrap(), 0);
                assert_rigid(&found.layout, &result, &report);
                assert!(report.lead_in.as_ref().unwrap().validation.valid);
                assert!(worse_leads(&lead_counts(old_plan), &report).is_empty());
                assert!(metrics(&report).material_area <= metrics(&original).material_area);
                let m = &report.placement_anchor.as_ref().unwrap()[0];
                let [x0, y0, x1, _] = old_plan.parts[0].bounds_mm;
                let low = 1.0 + lib.tolerance + LEAD_GUARD_MM;
                assert!((m.dy_mm - (low - y0).min(0.0)).abs() < 1e-9);
                let dx = if corner == CORNERS[0] {
                    (low - x0).min(0.0)
                } else {
                    (70.0 - low - x1).max(0.0)
                };
                assert!((m.dx_mm - dx).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn rotated_leads_at_kerf_015() {
        lead_angles(0.15);
    }

    #[test]
    fn rotated_leads_at_kerf_1() {
        lead_angles(1.0);
    }

    fn curved_parts() -> Library {
        let lib =
            svg(r#"<circle cx="20" cy="20" r="9"/><ellipse cx="60" cy="20" rx="14" ry="8"/>"#);
        assert_eq!(lib.parts.len(), 2);
        for (part, (id, radii)) in lib
            .parts
            .iter()
            .zip([("part-1", [9.0, 9.0]), ("part-2", [14.0, 8.0])])
        {
            assert_eq!(part.id, id);
            assert!(
                matches!(&part.outer.segments[0], crate::curves::Segment::Arc { radii: r, .. } if *r == radii)
            );
        }
        lib
    }

    fn curved_request(parts: Value, sheet: Value, kerf: f64) -> Request {
        request(json!({"parts":parts, "sheets":[sheet], "spacing_mm":0.5,
            "edge_spacing_mm":0.5, "lead_in":{"kerf_mm":kerf}}))
    }

    // Measure the library curves independently of the validator's flattening and grid.
    fn occupied_box(lib: &Library, layout: &Layout, plan: &LayoutPlan, sheet: &str) -> [f64; 4] {
        let lead_corners = plan
            .parts
            .iter()
            .filter(|p| p.sheet_id == sheet)
            .flat_map(|p| {
                let [x0, y0, x1, y1] = p.bounds_mm;
                [[x0, y0], [x1, y1]]
            });
        let curves = layout
            .placements
            .iter()
            .filter(|p| p.sheet_id == sheet)
            .flat_map(|p| {
                let part = lib.parts.iter().find(|part| part.id == p.part_id).unwrap();
                let transform = crate::curves::Affine::placement(&p.transform);
                part.outer
                    .flatten(1e-6)
                    .unwrap()
                    .into_iter()
                    .map(move |point| transform.apply(point))
            });
        let mut b = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for [x, y] in lead_corners.chain(curves) {
            b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        }
        b
    }

    fn check_curved_corners(lib: &Library, prep: &PreparedRequest, sheet_count: usize) {
        let stock = &prep.job.stocks[0];
        for corner in CORNERS {
            let (mut found, search_report) = run(prep, 1);
            assert_eq!(found.layout.sheets.len(), sheet_count);
            assert_eq!(
                found.layout.placements.len(),
                prep.job
                    .parts
                    .iter()
                    .map(|p| p.quantity as usize)
                    .sum::<usize>()
            );
            let plan = search_report.lead_in.as_ref().unwrap();
            for sheet in &found.layout.sheets {
                let [x0, y0, x1, y1] = occupied_box(lib, &found.layout, plan, &sheet.id);
                let dx = (stock.width - x1 - x0) / 2.0;
                let dy = (stock.height - y1 - y0) / 2.0;
                for p in found
                    .layout
                    .placements
                    .iter_mut()
                    .filter(|p| p.sheet_id == sheet.id)
                {
                    let [x, y, ..] = bounds(&prep.job, p);
                    place_at(&prep.job, p, x + dx, y + dy);
                }
            }
            check_found(prep, &mut found);
            let old = found.layout.clone();
            let original = prep.report(&old).unwrap();
            let counts = lead_counts(original.lead_in.as_ref().unwrap());
            let (result, report) = finish(&prep.job, found, corner, prep.lead_sources(), |l| {
                prep.report(l)
            })
            .unwrap();
            let moves = report.placement_anchor.as_ref().unwrap();
            assert!(
                moves.iter().all(|m| m.moved && m.reason.is_none()),
                "{corner:?}, kerf {}: {moves:?}",
                plan.options.kerf_mm
            );
            assert_rigid(&old, &result, &report);
            assert!(validate(&prep.job, &result.layout).unwrap().valid);
            let rebuilt = prep.report(&result.layout).unwrap();
            for r in [&report, &rebuilt] {
                assert!(r.validation.valid && r.lead_in.as_ref().unwrap().validation.valid);
                assert!(worse_leads(&counts, r).is_empty());
                assert!(metrics(r).material_area <= metrics(&original).material_area);
            }
            for m in moves {
                let [x0, y0, x1, _] = occupied_box(
                    lib,
                    &result.layout,
                    rebuilt.lead_in.as_ref().unwrap(),
                    &m.sheet_id,
                );
                let side = if corner == PlacementAnchor::BottomLeft {
                    assert!(m.dx_mm < 0.0);
                    x0
                } else {
                    assert!(m.dx_mm > 0.0);
                    stock.width - x1
                };
                assert!(m.dy_mm < 0.0);
                for gap in [side - prep.job.edge_clearance, y0 - prep.job.edge_clearance] {
                    assert!(
                        (0.0..=LEAD_GUARD_MM + 1e-4).contains(&gap),
                        "{corner:?}, {}: {gap} mm",
                        m.sheet_id
                    );
                }
            }
        }
    }

    #[test]
    fn curved_leads_reach_both_corners_on_one_sheet() {
        let lib = curved_parts();
        for kerf in [0.15, 1.0] {
            for part in &lib.parts {
                let req = curved_request(
                    json!([{"id":part.id,"quantity":2}]),
                    json!({"width_mm":80,"height_mm":60}),
                    kerf,
                );
                check_curved_corners(&lib, &req.prepare(&lib).unwrap(), 1);
            }
        }
    }

    #[test]
    fn curved_leads_move_both_sheets() {
        let lib = curved_parts();
        for kerf in [0.15, 1.0] {
            let req = curved_request(
                json!([{"id":"part-1","quantity":3},{"id":"part-2","quantity":1}]),
                json!({"width_mm":52,"height_mm":30,"count":3}),
                kerf,
            );
            check_curved_corners(&lib, &req.prepare(&lib).unwrap(), 2);
        }
    }

    #[test]
    fn curved_leads_anchor_after_search() {
        let lib = curved_parts();
        let mut req = curved_request(
            json!([{"id":"part-1","quantity":2}]),
            json!({"width_mm":80,"height_mm":60}),
            0.15,
        );
        req.placement_anchor = PlacementAnchor::BottomRight;
        let prep = req.prepare(&lib).unwrap();
        for seed in [1, 2] {
            let (_, report) = run(&prep, seed);
            assert!(report.lead_in.as_ref().unwrap().validation.valid);
            let moves = report.placement_anchor.unwrap();
            assert_eq!(moves.len(), 1);
            assert!(moves[0].moved, "seed {seed}: {moves:?}");
        }
    }

    #[test]
    fn an_unmeasurable_curve_box_leaves_every_sheet_as_found() {
        let lib = curved_parts();
        let prep = curved_request(
            json!([{"id":"part-1","quantity":3},{"id":"part-2","quantity":1}]),
            json!({"width_mm":52,"height_mm":30,"count":3}),
            0.15,
        )
        .prepare(&lib)
        .unwrap();
        let (found, original) = run(&prep, 1);
        let old = found.layout.clone();
        let mut calls = 0;
        // No placed part has a lead source, so the curve box cannot be built.
        let (result, report) = finish(&prep.job, found, CORNERS[1], Some(&Sources::new()), |l| {
            calls += 1;
            prep.report(l)
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(to_value(&result.layout).unwrap(), to_value(&old).unwrap());
        assert_eq!(
            to_value(&report.validation).unwrap(),
            to_value(&original.validation).unwrap()
        );
        let moves = report.placement_anchor.as_ref().unwrap();
        assert_eq!(moves.len(), old.sheets.len());
        assert!(
            moves
                .iter()
                .all(|m| !m.moved && m.reason == Some(AnchorReason::RevertedReport))
        );
    }

    fn two_sheets(with_leads: bool) -> PreparedRequest {
        let mut req = request(
            json!({"parts":[{"id":"part-1","quantity":2,"rotations":{"kind":"list","degrees":[0]}}],
            "sheets":[{"width_mm":19,"height_mm":19,"count":2}]}),
        );
        if with_leads {
            req.lead_in =
                Some(serde_json::from_value(json!({"kerf_mm":0.15,"length_mm":1})).unwrap());
        }
        req.prepare(&square()).unwrap()
    }

    fn centered(prep: &PreparedRequest) -> SheetResult {
        let (mut found, _) = run(prep, 2);
        assert_eq!(found.layout.sheets.len(), 2);
        for p in &mut found.layout.placements {
            place_at(&prep.job, p, 4.0, 5.0);
        }
        check_found(prep, &mut found);
        found
    }

    #[test]
    fn moved_report_failures_restore_original_transforms_and_report() {
        for with_leads in [false, true] {
            let prep = two_sheets(with_leads);
            let leads = prep.lead_sources();
            for failure in ["error", "invalid", "material", "sheets"] {
                let found = centered(&prep);
                let old = found.layout.clone();
                let original = prep.report(&old).unwrap();
                let mut calls = 0;
                let (result, report) = finish(&prep.job, found, CORNERS[1], leads, |l| {
                    calls += 1;
                    let mut r = prep.report(l)?;
                    if calls == 1 + usize::from(with_leads) {
                        assert_ne!(to_value(l).unwrap(), to_value(&old).unwrap());
                        match failure {
                            "error" => anyhow::bail!("report failed"),
                            "invalid" => r.validation.valid = false,
                            "material" => {
                                r.validation.metrics.as_mut().unwrap().material_area =
                                    metrics(&original).material_area + 1.0
                            }
                            _ => r.validation.metrics.as_mut().unwrap().sheets_used += 1,
                        }
                    }
                    Ok(r)
                })
                .unwrap();
                assert_eq!(calls, 2);
                assert_eq!(to_value(&old).unwrap(), to_value(&result.layout).unwrap());
                assert_eq!(
                    to_value(&original.validation).unwrap(),
                    to_value(&report.validation).unwrap()
                );
                let reason = if matches!(failure, "error" | "invalid") {
                    AnchorReason::RevertedReport
                } else {
                    AnchorReason::RevertedMaterial
                };
                assert!(
                    report
                        .placement_anchor
                        .as_ref()
                        .unwrap()
                        .iter()
                        .all(|m| m.reason == Some(reason))
                );
                assert_rigid(&old, &result, &report);
            }
        }
    }

    #[test]
    fn per_sheet_leads_use_found_counts_and_check_the_mixed_report() {
        let prep = two_sheets(true);
        let leads = prep.lead_sources();
        for third in ["accept", "error", "invalid", "material", "leads"] {
            let found = centered(&prep);
            let old = found.layout.clone();
            let first_sheet = &old.sheets[0].id;
            let mut calls = 0;
            let (result, report) = finish(&prep.job, found, CORNERS[1], leads, |l| {
                calls += 1;
                let mut r = prep.report(l)?;
                r.validation.backend = match calls {
                    1 => "found",
                    2 => "moved",
                    _ => "mixed",
                };
                let parts = &mut r.lead_in.as_mut().unwrap().parts;
                for p in parts {
                    // The other sheet starts and finishes with one shortened lead.
                    p.plan.reservations[0].shortened = &p.sheet_id != first_sheet;
                    if &p.sheet_id == first_sheet && calls == 2 {
                        if third == "accept" {
                            p.plan.reservations[0].shortened = true;
                        } else {
                            p.plan.flags.push(crate::lead_in::Flag {
                                contour_index: 0,
                                reason: "test".into(),
                            });
                        }
                    }
                    if calls == 3 && third == "leads" && &p.sheet_id != first_sheet {
                        p.plan.flags.push(crate::lead_in::Flag {
                            contour_index: 0,
                            reason: "test".into(),
                        });
                    }
                }
                if calls == 3 {
                    match third {
                        "error" => anyhow::bail!("mixed report failed"),
                        "invalid" => r.validation.valid = false,
                        "material" => {
                            r.validation.metrics.as_mut().unwrap().material_area += 1000.0
                        }
                        _ => {}
                    }
                }
                Ok(r)
            })
            .unwrap();
            assert_eq!(calls, 3);
            assert!(validate(&prep.job, &result.layout).unwrap().valid);
            assert_rigid(&old, &result, &report);
            let moves = report.placement_anchor.as_ref().unwrap();
            assert_eq!(moves[0].reason, Some(AnchorReason::RevertedLeads));
            if third == "accept" {
                assert!(moves[1].moved);
                assert_eq!(result.validation.backend, "mixed");
                assert_eq!(report.validation.backend, "mixed");
            } else {
                assert_eq!(to_value(&result.layout).unwrap(), to_value(&old).unwrap());
                assert_eq!(report.validation.backend, "found");
                assert!(!moves[1].moved);
            }
        }
    }

    #[test]
    fn worse_leads_on_every_moved_sheet_keep_the_found_report_without_a_third() {
        let prep = two_sheets(true);
        let found = centered(&prep);
        let old = found.layout.clone();
        let mut calls = 0;
        let (result, report) = finish(&prep.job, found, CORNERS[0], prep.lead_sources(), |l| {
            calls += 1;
            let mut r = prep.report(l)?;
            r.validation.backend = if calls == 1 { "found" } else { "moved" };
            // Both sheets start with no shortened lead and end with one each.
            for p in &mut r.lead_in.as_mut().unwrap().parts {
                p.plan.reservations[0].shortened = calls == 2;
            }
            Ok(r)
        })
        .unwrap();
        assert_eq!(calls, 2);
        assert_eq!(to_value(&result.layout).unwrap(), to_value(&old).unwrap());
        assert_eq!(report.validation.backend, "found");
        assert!(
            report
                .placement_anchor
                .as_ref()
                .unwrap()
                .iter()
                .all(|m| !m.moved && m.reason == Some(AnchorReason::RevertedLeads))
        );
    }

    #[test]
    fn final_common_length_and_leads_survive_a_translation() {
        let lib = svg(r#"<rect width="30" height="20"/>"#);
        let prep = request(json!({"parts":[{"id":"part-1","quantity":2}],
            "common_line":{"kerf_mm":0.15},"lead_in":{"kerf_mm":0.15},
            "sheets":[{"width_mm":110,"height_mm":80}]}))
        .prepare(&lib)
        .unwrap();
        let (mut found, _) = run(&prep, 1);
        for (i, p) in found.layout.placements.iter_mut().enumerate() {
            p.transform = RigidTransform::default();
            place_at(&prep.job, p, 20.0 + 30.15 * i as f64, 20.0);
        }
        check_found(&prep, &mut found);
        let original = prep.report(&found.layout).unwrap();
        let length = |r: &CuttingReport| {
            r.common_line
                .as_ref()
                .unwrap()
                .iter()
                .map(|s| s.shared_length_mm)
                .sum::<f64>()
        };
        assert!(length(&original) >= 19.99);
        let (result, report) = finish(&prep.job, found, CORNERS[1], prep.lead_sources(), |l| {
            prep.report(l)
        })
        .unwrap();
        assert!(validate(&prep.job, &result.layout).unwrap().valid);
        assert!(report.placement_anchor.as_ref().unwrap()[0].moved);
        assert!((length(&report) - length(&original)).abs() < 1e-8);
        assert!(worse_leads(&lead_counts(original.lead_in.as_ref().unwrap()), &report).is_empty());
        assert!(metrics(&report).material_area <= metrics(&original).material_area);
    }

    #[test]
    fn multi_sheet_fill_moves_only_plain_stock_in_layout_order() {
        let lib = square();
        for mode in ["fill_area", "fill_priority"] {
            let mut req = request(
                json!({"mode":mode,"parts":[{"id":"part-1","quantity":3,"priority":2}],
                "sheets":[{"id":"damaged","width_mm":17,"height_mm":17,"count":1,"defects_mm":[{"outer":[[7,16],[9,16],[9,17],[7,17]]}]},
                          {"id":"plain","width_mm":18,"height_mm":18,"count":1}]}),
            );
            let (found, original) = run(&req.prepare(&lib).unwrap(), 1);
            req.placement_anchor = CORNERS[1];
            let (result, report) = run(&req.prepare(&lib).unwrap(), 1);
            assert_eq!(metrics(&report).placed_parts, 2);
            assert_eq!(result.layout.sheets.len(), 2);
            assert_rigid(&found.layout, &result, &report);
            for (s, m) in result
                .layout
                .sheets
                .iter()
                .zip(report.placement_anchor.as_ref().unwrap())
            {
                if s.stock_id == "damaged" {
                    assert_eq!(m.reason, Some(AnchorReason::NotPlainStock));
                } else {
                    assert!(m.moved);
                }
            }
            assert!(metrics(&report).material_area <= metrics(&original).material_area);
        }
        let prep = two_sheets(false);
        let found = centered(&prep);
        let old = found.layout.clone();
        let (result, report) =
            finish(&prep.job, found, CORNERS[1], None, |l| prep.report(l)).unwrap();
        assert!(
            report
                .placement_anchor
                .as_ref()
                .unwrap()
                .iter()
                .all(|m| m.moved)
        );
        assert!(validate(&prep.job, &result.layout).unwrap().valid);
        assert_rigid(&old, &result, &report);
    }

    #[test]
    fn outlined_sheet_and_empty_fill_need_only_the_found_report() {
        let lib = square();
        for empty in [false, true] {
            let size = if empty { 5 } else { 30 };
            let mut req = request(
                json!({"mode":"fill_area","sheets":[{"width_mm":size,"height_mm":size,
                "outline_mm":[{"outer":[[0,0],[size,0],[size,size],[0,size]]}]}]}),
            );
            for with_leads in [false, true] {
                req.lead_in =
                    with_leads.then(|| serde_json::from_value(json!({"kerf_mm":0.15})).unwrap());
                let prep = req.prepare(&lib).unwrap();
                let (found, _) = run(&prep, 0);
                let old = found.layout.clone();
                let mut calls = 0;
                let (result, report) =
                    finish(&prep.job, found, CORNERS[1], prep.lead_sources(), |l| {
                        calls += 1;
                        prep.report(l)
                    })
                    .unwrap();
                assert_eq!(calls, 1);
                let moves = report.placement_anchor.as_ref().unwrap();
                assert_eq!(moves.len(), usize::from(!empty));
                assert!(
                    moves
                        .iter()
                        .all(|m| m.reason == Some(AnchorReason::NotPlainStock))
                );
                assert_eq!(to_value(&result.layout).unwrap(), to_value(&old).unwrap());
                assert_eq!(metrics(&report).placed_parts, usize::from(!empty));
            }
        }
    }

    #[test]
    fn rider_moves_with_the_host() {
        let lib =
            svg(r#"<path d="M0 0H40V30H0Z M5 5V25H35V5Z"/><rect x="60" width="6" height="6"/>"#);
        let mut req = request(json!({"sheets":[{"width_mm":70,"height_mm":50,"count":1}],
            "common_line":{"kerf_mm":0.15,"allow_part_in_hole":true}}));
        let (found, _) = run(&req.prepare(&lib).unwrap(), 0);
        req.placement_anchor = CORNERS[1];
        let (result, report) = run(&req.prepare(&lib).unwrap(), 0);
        assert_eq!(found.riders, 1);
        assert_eq!(result.riders, found.riders);
        assert!(report.placement_anchor.as_ref().unwrap()[0].moved);
        assert_rigid(&found.layout, &result, &report);
    }

    #[test]
    fn best_of_three_seeds_keeps_the_material_bound() {
        let lib = square();
        let mut req = request(json!({"parts":[{"id":"part-1","quantity":5}],
            "sheets":[{"width_mm":55,"height_mm":40}],"spacing_mm":1}));
        let mut best = Vec::new();
        for anchor in [PlacementAnchor::None, CORNERS[1]] {
            req.placement_anchor = anchor;
            let prep = req.prepare(&lib).unwrap();
            best.push(
                (0..3)
                    .map(|seed| metrics(&run(&prep, seed).1).material_area)
                    .reduce(f64::min)
                    .unwrap(),
            );
        }
        assert!(best[1] <= best[0]);
    }

    #[test]
    fn live_preview_uses_search_geometry_and_keeps_search_material() {
        let lib = square();
        for with_leads in [false, true] {
            let mut req = request(json!({"sheets":[{"width_mm":60,"height_mm":30}]}));
            req.lead_in =
                with_leads.then(|| serde_json::from_value(json!({"kerf_mm":1.0})).unwrap());
            let snapshots = |req: &Request| {
                let prep = req.prepare(&lib).unwrap();
                let mut frames = Vec::new();
                prep.optimize(options(0), |p, get| {
                    if let Some(l) = get() {
                        frames.push((p.material, l));
                    }
                })
                .unwrap();
                frames
            };
            let raw = snapshots(&req);
            req.placement_anchor = CORNERS[1];
            let moved = snapshots(&req);
            assert!(!raw.is_empty());
            assert_eq!(raw.len(), moved.len());
            let (job, outlines) = req.job(&lib).unwrap();
            let collision = req
                .lead_in
                .map(|o| crate::lead_in::prepare(&job, &outlines, o, &HashMap::new()).unwrap());
            let search_job = collision.as_ref().map_or(&job, |p| &p.collision_job);
            for ((material, found), (anchored_material, preview)) in raw.iter().zip(&moved) {
                assert_eq!(material, anchored_material);
                assert!(validate(search_job, preview).unwrap().valid);
                assert_eq!(preview.placements.len(), 1);
                let [_, y0, x1, _] = bounds(search_job, &found.placements[0]);
                let b = bounds(search_job, &preview.placements[0]);
                let inset =
                    search_job.edge_clearance + if with_leads { LEAD_GUARD_MM } else { GUARD_MM };
                assert!((b[1] - y0.min(inset)).abs() < 1e-6);
                assert!((b[2] - x1.max(60.0 - inset)).abs() < 1e-6);
            }
        }
    }
}
