//! First fixed-sheet constructor. Search uses jagua; the independent checker is
//! used only for source-contract preflight and final acceptance, never placement.
//! Holed exteriors and multipart hulls are conservative collision proxies. Source
//! geometry is never rewritten. This is a starting solution, not the M2 optimiser.
use std::sync::{Arc, OnceLock};

use crate::control::Control;
use anyhow::{Context, Result, ensure};
use jagua_rs::{
    collision_detection::{CDEConfig, hazards::filter::NoFilter},
    entities::{Container, Item, Layout as SearchLayout},
    geometry::{
        DTransformation,
        fail_fast::SPSurrogateConfig,
        geo_traits::TransformableFrom,
        primitives::{Point, Rect, SPolygon},
    },
    io::{
        ext_repr::{
            ExtContainer, ExtItem, ExtOrientation, ExtQualityZone, ExtRotation, ExtSPolygon,
            ExtShape,
        },
        import::Importer,
    },
};
use nestbolt_validator::{
    Footprint, Polygon, RigidTransform, Units,
    job::{Job, Layout, Mode, Part, Placement, Rotations, Sheet, Stock},
};
use serde::Serialize;

mod repair;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub seed: u64,
    /// Per orientation, per attempted sheet region. Deterministic work quota.
    pub random_samples: u32,
    /// Initial free-angle grid; explicit/list/step permissions remain authoritative.
    pub free_rotations: u32,
}

#[cfg(test)]
mod separation_tests;

#[cfg(test)]
mod order_tests {
    use super::*;

    #[test]
    fn diversified_anchors_preserve_constraints_and_replay_both_allowed_orientations() {
        let mut job: Job =
            serde_json::from_str(include_str!("../../../examples/validation-job.json")).unwrap();
        job.parts.truncate(1);
        let source = serde_json::to_value(&job).unwrap();
        let prepared = PreparedJob::new(&job).unwrap();
        for right in [false, true] {
            let mut seen = [false; 2];
            for seed in 0..8 {
                let run = || {
                    prepared
                        .construct_ordered(
                            Options {
                                seed,
                                random_samples: 0,
                                ..Default::default()
                            },
                            None,
                            None,
                            Refinement::Diversified { right },
                            &mut Control::unlimited(),
                        )
                        .unwrap()
                };
                let result = run();
                assert!(
                    nestbolt_validator::job::validate(&job, &result.layout)
                        .unwrap()
                        .valid
                );
                assert_eq!(
                    serde_json::to_value(&result).unwrap(),
                    serde_json::to_value(run()).unwrap()
                );
                let transform = result.layout.placements[0].transform;
                assert!(!transform.mirrored);
                assert!(
                    transform.rotation_radians == 0.0
                        || transform.rotation_radians == std::f64::consts::PI
                );
                seen[usize::from(transform.rotation_radians > 0.0)] = true;
                let bounds = nestbolt_validator::Footprint::new(
                    &job.parts[0].geometry[0],
                    job.units,
                    transform,
                )
                .unwrap()
                .bounds();
                if right {
                    assert!(bounds[0] > 530.0 && bounds[2] < 595.0);
                } else {
                    assert!(bounds[0] > 5.0 && bounds[2] < 70.0);
                }
                assert!(bounds[1] > 5.0 && bounds[3] < 50.0);
            }
            assert!(seen.into_iter().all(|value| value));
        }
        assert_eq!(serde_json::to_value(&job).unwrap(), source);
    }

    #[test]
    fn diversified_first_orientation_keeps_trying_when_an_angle_does_not_fit() {
        let mut job: Job =
            serde_json::from_str(include_str!("../../../examples/validation-job.json")).unwrap();
        job.parts.truncate(1);
        job.parts[0].rotations = Rotations::List {
            degrees: vec![0.0, 90.0],
        };
        job.stocks[0].width = 55.0;
        job.stocks[0].height = 80.0;
        let prepared = PreparedJob::new(&job).unwrap();
        for seed in 0..8 {
            let result = prepared
                .construct_ordered(
                    Options {
                        seed,
                        random_samples: 0,
                        ..Default::default()
                    },
                    None,
                    None,
                    Refinement::Diversified {
                        right: seed % 2 == 0,
                    },
                    &mut Control::unlimited(),
                )
                .unwrap();
            assert!(
                nestbolt_validator::job::validate(&job, &result.layout)
                    .unwrap()
                    .valid
            );
            assert_eq!(
                result.layout.placements[0].transform.rotation_radians,
                std::f64::consts::FRAC_PI_2
            );
        }
    }

    #[test]
    fn remembering_blocked_positions_changes_no_construction() {
        let mut job: Job =
            serde_json::from_str(include_str!("../../../examples/validation-job.json")).unwrap();
        // More copies than fit on two small sheets, so that many searches fail.
        job.mode = Mode::FillArea;
        for part in &mut job.parts {
            part.quantity = 14;
            part.allow_mirror = true;
            // Turns that differ in size, which a shuffled search must not mix up.
            part.rotations = Rotations::List {
                degrees: vec![0.0, 90.0, 180.0],
            };
        }
        (job.stocks[0].width, job.stocks[0].height) = (200.0, 140.0);
        job.stocks[0].count = Some(1);
        let mut remnant = job.stocks[0].clone();
        remnant.id = "remnant".into();
        remnant.outline = [0.0, 110.0]
            .map(|x| nestbolt_validator::job::rectangle(x, 0.0, 90.0, 140.0))
            .into();
        job.stocks.push(remnant);
        let prepared = PreparedJob::new(&job).unwrap();
        assert_eq!(prepared.containers[1].len(), 2);
        let count = job.parts.len();
        let interleaved: Vec<_> = (0..14)
            .flat_map(|copy| (0..count).map(move |part| (part, copy)))
            .collect();
        for refinement in [
            Refinement::None,
            Refinement::Translation,
            Refinement::Contacts,
            Refinement::Diversified { right: false },
            Refinement::Diversified { right: true },
        ] {
            for order in [None, Some(&interleaved[..])] {
                for checks in [None, Some(100), Some(3000), Some(20000)] {
                    // Nothing remembered, a memory that keeps overflowing, and the real one.
                    let [plain, small, full] = [0, 1500, Memory::LIMIT].map(|limit| {
                        let mut control = Control::new(checks, None);
                        let result = prepared.construct_remembering(
                            Options {
                                seed: 5,
                                random_samples: 8,
                                ..Options::default()
                            },
                            order,
                            None,
                            refinement,
                            Memory::new(limit),
                            &mut control,
                        );
                        let quick = result.as_ref().map_or(0, |r| r.surrogate_rejections);
                        let result = result.map(|r| {
                            assert!(r.layout.sheets.len() == 2 && r.unplaced > 0);
                            (serde_json::to_value(&r.layout).unwrap(), r.collision_checks)
                        });
                        let result = result.map_err(|e| e.to_string());
                        ((result, control.collision_checks()), quick)
                    });
                    assert_eq!(plain.0, small.0);
                    assert_eq!(plain.0, full.0);
                    if checks.is_none() {
                        // By area, no part's list outgrows the small limit before it is forgotten.
                        assert!(full.1 <= small.1 && small.1 < plain.1);
                        assert!(order.is_none() || full.1 < small.1);
                    }
                }
            }
        }
    }

    #[test]
    fn interleaved_order_preserves_copy_identity_and_rejects_missing_or_duplicate_copies() {
        let mut job: Job =
            serde_json::from_str(include_str!("../../../examples/validation-job.json")).unwrap();
        for part in &mut job.parts {
            part.quantity = 2;
        }
        job.stocks[0].count = None;
        let original = serde_json::to_string(&job).unwrap();
        let prepared = PreparedJob::new(&job).unwrap();
        let order = [(2, 1), (0, 0), (1, 1), (2, 0), (1, 0), (0, 1)];
        let run = |order: &[(usize, u32)]| {
            prepared.construct_ordered(
                Options {
                    random_samples: 0,
                    ..Options::default()
                },
                Some(order),
                None,
                Refinement::Contacts,
                &mut Control::unlimited(),
            )
        };
        let result = run(&order).unwrap();
        assert!(result.complete);
        assert!(
            nestbolt_validator::job::validate(&job, &result.layout)
                .unwrap()
                .valid
        );
        let identities: Vec<_> = result
            .layout
            .placements
            .iter()
            .map(|p| (p.part_id.as_str(), p.copy_index))
            .collect();
        let expected: Vec<_> = order
            .iter()
            .map(|&(index, copy)| (job.parts[index].id.as_str(), copy))
            .collect();
        assert_eq!(identities, expected);
        assert_eq!(original, serde_json::to_string(&job).unwrap());
        for replacement in [(2, 1), (0, 2), (3, 0)] {
            let mut invalid = order;
            invalid[5] = replacement;
            assert!(run(&invalid).is_err());
        }
        assert!(run(&order[..5]).is_err());
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            seed: 0,
            random_samples: 64,
            free_rotations: 4,
        }
    }
}

impl Options {
    fn valid_budget(self) -> bool {
        (1..=360).contains(&self.free_rotations) && self.random_samples <= 100_000
    }
}

#[derive(Debug, Serialize)]
pub struct Construction {
    pub algorithm: &'static str,
    pub seed: u64,
    pub collision_checks: u64,
    /// Checks that the quick test of a part's inner discs settled. Positions known
    /// to be blocked count in `collision_checks` only.
    pub surrogate_rejections: u64,
    pub proxy_notes: Vec<String>,
    pub complete: bool,
    pub unplaced: u32,
    pub layout: Layout,
}

/// A trial layout that failed its own original-geometry check. jagua's
/// single-precision collision tests can miss a crossing that falls exactly on
/// a vertex of both outlines (each adjacent edge test rounds just outside, and
/// neither interior point lies in the other part), so a trial may overlap.
/// Search loops discard such a trial and keep their checked incumbent.
#[derive(Debug)]
pub struct Rejected(pub String);

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Rejected {}

/// A part whose collision outline fits no stock region at any angle the
/// constructor may use (see [`PreparedJob::ensure_parts_fit`]).
#[derive(Debug)]
pub struct Unfit {
    /// The part's id.
    pub part: String,
}

impl std::fmt::Display for Unfit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "part {} does not fit any sheet at its allowed rotations while keeping the edge \
             spacing from the usable sheet edges; more time will not help",
            self.part
        )
    }
}

impl std::error::Error for Unfit {}

/// Fail with [`Rejected`] unless every violation is an allowed unplaced copy
/// (`partial`) or there are none at all.
pub(crate) fn check_trial(
    report: &nestbolt_validator::job::Report,
    partial: bool,
    what: &str,
) -> Result<()> {
    let ok = if partial {
        report.violations.iter().all(|v| v.code == "quantity")
    } else {
        report.valid
    };
    if ok {
        Ok(())
    } else {
        Err(Rejected(format!(
            "{what} failed independent original-geometry validation: {:?}",
            report.violations
        ))
        .into())
    }
}

#[derive(Clone)]
struct Region {
    layout: SearchLayout,
    boxes: Vec<[f32; 4]>,
    contact_anchors: Vec<Point>,
    search_bounds: [f32; 4],
    nudge: f32,
}
struct OpenSheet {
    stock: usize,
    regions: Vec<Region>,
}
/// The positions one part cannot take in one region, among those that stay the same
/// from copy to copy: the corners, and the places beside each placed box. A
/// construction only ever adds parts, so a blocked position stays blocked. One list
/// per turn and mirroring, in the order the positions are generated.
#[derive(Default)]
struct Blocked {
    lists: Vec<Vec<bool>>,
    /// Bytes in use, spare capacity aside.
    size: usize,
}
impl Blocked {
    fn has(&self, turn: usize, position: usize) -> bool {
        self.lists
            .get(turn)
            .is_some_and(|list| list.get(position) == Some(&true))
    }
    fn add(&mut self, turn: usize, position: usize) {
        if self.lists.len() <= turn {
            self.size += (turn + 1 - self.lists.len()) * size_of::<Vec<bool>>();
            self.lists.resize_with(turn + 1, Vec::new);
        }
        let list = &mut self.lists[turn];
        if list.len() <= position {
            self.size += position + 1 - list.len();
            list.resize(position + 1, false);
        }
        list[position] = true;
    }
}
/// The blocked positions a construction remembers, by part, sheet and region.
/// Forgetting some costs repeated tests and changes no result, so the total stays
/// within a limit.
struct Memory {
    blocked: std::collections::BTreeMap<(usize, usize, usize), Blocked>,
    size: usize,
    limit: usize,
}
impl Memory {
    /// In bytes.
    const LIMIT: usize = 1 << 24;
    fn new(limit: usize) -> Self {
        Self {
            blocked: std::collections::BTreeMap::new(),
            size: 0,
            limit,
        }
    }
    fn take(&mut self, key: (usize, usize, usize)) -> Blocked {
        let blocked = self.blocked.remove(&key).unwrap_or_default();
        self.size -= blocked.size;
        blocked
    }
    fn put(&mut self, key: (usize, usize, usize), blocked: Blocked) {
        if blocked.size == 0 {
            return;
        }
        self.size += blocked.size;
        self.blocked.insert(key, blocked);
        if self.size > self.limit {
            self.blocked.clear();
            self.size = 0;
        }
    }
    fn forget(&mut self, part: usize) {
        while let Some((&key, _)) = self.blocked.range((part, 0, 0)..(part + 1, 0, 0)).next() {
            self.take(key);
        }
    }
}
#[derive(Clone, Copy)]
struct Candidate {
    internal: DTransformation,
    external: RigidTransform,
    bounds: [f32; 4],
    cost: f32,
}

// A specified, platform-independent integer stream; no entropy or thread order.
struct Random(u64);
struct SearchState<'a, 'b> {
    random: Random,
    contact_random: Random,
    angle_random: Option<Random>,
    right: bool,
    contacts: bool,
    checks: u64,
    surrogate_rejections: u64,
    control: &'a mut Control<'b>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refinement {
    None,
    Translation,
    Contacts,
    /// Later repacks vary the first feasible orientation and horizontal anchor.
    Diversified {
        right: bool,
    },
}
impl Random {
    fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((z ^ (z >> 31)) >> 40) as f32 / 16777216.0
    }
}

impl<'a, 'b> SearchState<'a, 'b> {
    fn new(seed: u64, contacts: bool, control: &'a mut Control<'b>) -> Self {
        Self {
            random: Random(seed),
            contact_random: Random(seed ^ 0xa0761d6478bd642f),
            angle_random: None,
            right: false,
            contacts,
            checks: 0,
            surrogate_rejections: 0,
            control,
        }
    }

    fn before_collision(&mut self) -> Result<()> {
        self.control.before_collision()?;
        self.checks += 1;
        Ok(())
    }

    fn cost(&self, bounds: [f32; 4]) -> f32 {
        bounds[3] + 0.001 * if self.right { -bounds[0] } else { bounds[2] }
    }
}

/// Monotone-chain hull in source f64 coordinates, before the collision copy is
/// converted to f32. This encloses every component, including their empty gaps.
fn hull(mut points: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    let cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let mut result = Vec::new();
    for p in &points {
        while result.len() >= 2
            && cross(result[result.len() - 2], result[result.len() - 1], *p) <= 0.0
        {
            result.pop();
        }
        result.push(*p);
    }
    let lower = result.len();
    for p in points.iter().rev().skip(1) {
        while result.len() > lower
            && cross(result[result.len() - 2], result[result.len() - 1], *p) <= 0.0
        {
            result.pop();
        }
        result.push(*p);
    }
    result.pop();
    result
}

/// The conservative collision outline shared by every search stage: one hull
/// around multipart components, otherwise the outer contour with holes reserved.
pub(crate) fn proxy_points(part: &Part) -> Vec<[f64; 2]> {
    if part.geometry.len() > 1 {
        hull(part.geometry.iter().flat_map(|p| p.outer.clone()).collect())
    } else {
        part.geometry[0].outer.clone()
    }
}

/// Scale-dependent floating-point guard for conversion, centering, rotation and
/// source-transform reconstruction, shared by the constructor and sheet search.
pub(crate) fn conversion_guard(job: &Job) -> f64 {
    let magnitude = job
        .parts
        .iter()
        .flat_map(|p| &p.geometry)
        .flat_map(|p| &p.outer)
        .flat_map(|p| p.iter())
        .copied()
        .map(f64::abs)
        .chain(job.stocks.iter().flat_map(|s| [s.width, s.height]))
        .fold(1.0, f64::max);
    (magnitude * 32.0 * f32::EPSILON as f64).max(0.00002 / job.units.to_mm())
}

/// jagua-rs 2.0 drops every vertex closer than this share of a polygon's
/// diameter to the previous kept one (`SPolygon::MIN_EDGE_LENGTH_RATIO`, 1e-5),
/// with 2% headroom for the diameter an inflated outline gains.
const SHORT_EDGE_RATIO: f64 = 1.02e-5;

/// The `min_item_separation` that keeps original outlines at least `required`
/// apart (and `required` from stock edges) in jagua's collision shapes.
///
/// jagua inflates items and zones, and deflates containers, by half the
/// separation with inscribed 0.1-radian round joins, then rebuilds each
/// polygon without its short edges. Each side must therefore keep
/// `(required + guard) / 2` after three losses:
/// - the round joins' chord deficit, `1 - cos(0.05)` of the offset;
/// - vertex removal in a part outline and again in its offset, each moving
///   the boundary by less than the part's shortest allowed edge;
/// - on stock-scale shapes (sheet walls, the end blocker, defects, remnant
///   outlines), whose shortest allowed edge is far larger, corner arcs thinned
///   to chords or cut off where an arc meets the next edge. Rectangles lose
///   only at those arcs; drawn outlines and defects may also have short edges
///   of their own and take the general bound.
pub(crate) fn engine_separation(job: &Job, required: f64) -> f64 {
    grown_engine_separation(job, required, 0.0)
}

/// Whether a stock in use draws edges of its own, a remnant outline or
/// defects, which stay where they are drawn.
fn has_drawn_edges(job: &Job) -> bool {
    job.stocks
        .iter()
        .filter(|s| s.count != Some(0))
        .any(|s| !s.outline.is_empty() || !s.defects.is_empty())
}

/// How far the constructor moves its sheet walls and margin zones outwards, in
/// job units (inwards when negative): the part spacing less the edge spacing,
/// zero when the two are equal. Drawn edges, a remnant outline or defects, only
/// ever move inwards, by the same amount (see [`drawn_edges`]).
///
/// The constructor's separation keeps the part spacing plus the guard between
/// an original outline and every collision boundary, sheet walls and margin
/// zones included. Moved by this much, those boundaries leave `edge_clearance`
/// plus the guard to the usable sheet edges instead.
pub(crate) fn edge_slack(job: &Job) -> f64 {
    job.clearance - job.edge_clearance
}

/// A stock's own outline and defects with the material lost to an edge spacing
/// `inset` larger than the part spacing taken off: outlines shrunk and defects
/// grown. The part spacing then does for the rest, between parts and from
/// these edges. Pieces too narrow to outlast the deflation by half the
/// `separation` hold no parts and are left out.
fn drawn_edges(
    stock: &Stock,
    units: Units,
    inset: f64,
    separation: f64,
) -> Result<(Vec<Polygon>, Vec<Polygon>)> {
    if inset <= 0.0 {
        return Ok((stock.outline.clone(), stock.defects.clone()));
    }
    let footprint =
        |polygons: &[Polygon]| Footprint::from_polygons(polygons, units, RigidTransform::default());
    let mut outline = vec![];
    if !stock.outline.is_empty()
        && let Some(shrunk) = footprint(&stock.outline)?.shrink(inset)?
    {
        let sliver = separation / 2.0 + 4.0 * SHORT_EDGE_RATIO * stock.width.hypot(stock.height);
        for piece in shrunk.polygons()? {
            // The deflated region ignores holes, which are zones inside it.
            let filled = Polygon {
                outer: piece.outer.clone(),
                holes: vec![],
            };
            if footprint(&[filled])?.shrink(sliver)?.is_some() {
                outline.push(piece);
            }
        }
    }
    let mut defects = vec![];
    for defect in &stock.defects {
        let filled = Polygon {
            outer: defect.outer.clone(),
            holes: vec![],
        };
        defects.extend(footprint(&[filled])?.expand(inset)?.polygons()?);
    }
    Ok((outline, defects))
}

/// [`engine_separation`] for stocks whose walls and margin zones extend `grow`
/// beyond each side of the sheet (lie inside it when negative), as the
/// constructor builds them (see [`edge_slack`]); with `grow` zero the two are
/// the same.
pub(crate) fn grown_engine_separation(job: &Job, required: f64, grow: f64) -> f64 {
    let guard = conversion_guard(job);
    let need = (required + guard) / 2.0;
    let grown = 2.0 * (required + guard);
    let part_diameter = job
        .parts
        .iter()
        .map(|part| {
            let points = || part.geometry.iter().flat_map(|p| p.outer.iter());
            let span = |axis: usize| {
                let (low, high) = points().fold((f64::MAX, f64::MIN), |(low, high), p| {
                    (low.min(p[axis]), high.max(p[axis]))
                });
                (high - low).max(0.0)
            };
            span(0).hypot(span(1))
        })
        .fold(0.0, f64::max);
    let stock_diameter = job
        .stocks
        .iter()
        .map(|s| {
            (s.width + 2.0 * grow)
                .max(0.0)
                .hypot((s.height + 2.0 * grow).max(0.0))
        })
        .fold(0.0, f64::max);
    let part_edge = SHORT_EDGE_RATIO * (part_diameter + grown);
    let stock_edge = SHORT_EDGE_RATIO * (stock_diameter + grown);
    let chord = 0.05_f64.cos();
    let part_half = (need + 2.0 * part_edge) / chord;
    let stock_half = if has_drawn_edges(job) {
        (need + 2.0 * stock_edge) / chord
    } else {
        // Margin left at a rectangle's corner arcs after an offset of `half`:
        // kept arc vertices lie at most two short edges plus one 0.1-radian
        // step apart, and an arc may end up to two short edges early.
        let kept = |half: f64| {
            let chord = ((2.0 * stock_edge + 0.1 * half) / (2.0 * half)).min(1.0);
            let cut = (stock_edge / half).min(1.0);
            half * (1.0 - chord * chord).sqrt().min(1.0 - 2.0 * cut * cut)
        };
        // `kept` grows with the offset; bisect for the smallest that suffices.
        let (mut low, mut high) = (need, need / chord + 4.0 * stock_edge);
        while kept(high) < need {
            high += 0.01 * need + 4.0 * stock_edge;
        }
        for _ in 0..64 {
            let middle = 0.5 * (low + high);
            if kept(middle) >= need {
                high = middle;
            } else {
                low = middle;
            }
        }
        high
    };
    2.0 * part_half.max(stock_half)
}

fn shape(points: &[[f64; 2]]) -> ExtShape {
    let mut points: Vec<_> = points.iter().map(|p| (p[0] as f32, p[1] as f32)).collect();
    points.dedup();
    if points.first() == points.last() {
        points.pop();
    }
    ExtShape::SimplePolygon(ExtSPolygon(points))
}

/// Free-rotation scan for parts that fit no stock region at a grid angle: 3,600
/// steps of 0.1 degree, keeping the middles of at most four runs of fitting steps.
const FIT_SCAN_STEPS: u32 = 3600;
const FIT_ANGLES: usize = 4;
/// When no step fits, the scan bisects between steps down to a microradian,
/// about f32's angle resolution near a full turn, with at most this many tests.
const FIT_RESOLUTION_RADIANS: f64 = 1e-6;
const FIT_REFINE_TESTS: u32 = 20_000;

/// A free part's angles from the scan, in degrees, and whether the scan rules
/// out every angle when it finds none.
#[derive(Debug)]
struct Fitting {
    angles: Vec<f64>,
    /// No angle fits: the bisection excluded every gap between steps.
    unfit: bool,
}

/// The collision shape turned to an allowed orientation, as placement search
/// turns it before translating: jagua's rotation and the turned bounding box.
fn orient(item: &Item, angle: f64, mirrored: bool, buffer: &mut SPolygon) -> (f32, Rect) {
    // jagua reflects X; original contract reflects Y. Keep the exact
    // allowed f64 angle for output, rather than round-tripping f32 trig.
    let rotation = (angle + if mirrored { std::f64::consts::PI } else { 0.0 }) as f32;
    let base = DTransformation::new(rotation, (0.0, 0.0)).with_reflection(mirrored);
    buffer.transform_from(item.shape_cd(), &base.compose());
    (rotation, buffer.bbox())
}

/// The lower-left corners `[min_x, min_y, max_x, max_y]` at which a `width` by
/// `height` box stays `nudge` inside a region's search bounds, if any.
fn corners(sheet: [f32; 4], nudge: f32, width: f32, height: f32) -> Option<[f32; 4]> {
    let min_x = sheet[0] + nudge;
    let min_y = sheet[1] + nudge;
    let max_x = sheet[2] - width - nudge;
    let max_y = sheet[3] - height - nudge;
    (!(min_x > max_x || min_y > max_y)).then_some([min_x, min_y, max_x, max_y])
}

fn angles(part: &Part, options: Options) -> Result<Vec<f64>> {
    Ok(match &part.rotations {
        Rotations::Free => (0..options.free_rotations)
            .map(|i| i as f64 * 360.0 / options.free_rotations as f64)
            .collect(),
        Rotations::List { degrees } => degrees.clone(),
        Rotations::Step { degrees } => {
            let count = (360.0 / degrees).ceil();
            ensure!(
                count <= 65536.0,
                "rotation step needs more than 65,536 candidates"
            );
            (0..count as u32).map(|i| i as f64 * degrees).collect()
        }
    })
}

/// Whether a rectangular sheet's walls, moved `grow` (negative: inwards), leave
/// it no room once jagua deflates them by half the `separation`: too small for
/// the spacing, or a sliver whose short sides jagua's short-edge removal would
/// drop (`SPolygon::MIN_EDGE_LENGTH_RATIO` of its diameter, with the headroom
/// of [`SHORT_EDGE_RATIO`]), leaving a line. Such a size takes no parts, as one
/// with no sheets left does, and the fit check names a part that fits no size.
fn is_closed_in(stock: &Stock, grow: f64, separation: f64) -> bool {
    if !stock.outline.is_empty() {
        return false;
    }
    let width = stock.width + 2.0 * grow;
    let height = stock.height + 2.0 * grow;
    let shortest = SHORT_EDGE_RATIO * width.max(0.0).hypot(height.max(0.0));
    width - separation <= shortest || height - separation <= shortest
}

/// A stock's collision regions. A rectangular sheet and its margin zones extend
/// `grow` (see [`edge_slack`]) beyond each sheet edge, or lie inside it when
/// `grow` is negative; drawn edges move only inwards (see [`drawn_edges`]).
fn container_regions(
    stock: &Stock,
    units: Units,
    index: usize,
    importer: &Importer,
    grow: f64,
    separation: f64,
) -> Result<Vec<Container>> {
    let (outline, defects) = drawn_edges(stock, units, -grow, separation)?;
    let mut zones: Vec<_> = defects
        .iter()
        .map(|p| ExtQualityZone {
            quality: 0,
            shape: shape(&p.outer),
        })
        .collect();
    let m = stock.margins;
    // With `grow` zero these are the sheet's own coordinates, bit for bit.
    let (low, width, height) = (
        0.0 - grow,
        stock.width + 2.0 * grow,
        stock.height + 2.0 * grow,
    );
    for (x, y, w, h) in [
        (low, low, m.left, height),
        (stock.width - m.right + grow, low, m.right, height),
        (low, low, width, m.bottom),
        (low, stock.height - m.top + grow, width, m.top),
    ] {
        if w > 0.0 && h > 0.0 {
            // Jagua's depth-limited pole search can miss a second interior
            // point in a very thin inflated margin. Partition only these
            // artificial barriers; their union and its offset stay identical.
            // Ordinary margins retain their existing collision representation.
            let count = (w.max(h) / (256.0 * w.min(h))).ceil().max(1.0);
            ensure!(
                count <= 4096.0,
                "sheet margin is too thin relative to its length; increase the margin or reduce the sheet size"
            );
            for i in 0..count as usize {
                let a = i as f64 / count;
                let b = (i + 1) as f64 / count;
                let (left, bottom, right, top) = if w > h {
                    (x + w * a, y, x + w * b, y + h)
                } else {
                    (x, y + h * a, x + w, y + h * b)
                };
                // Adjacent endpoints use the same f32 value, avoiding seams.
                zones.push(ExtQualityZone {
                    quality: 0,
                    shape: ExtShape::Rectangle {
                        x_min: left as f32,
                        y_min: bottom as f32,
                        width: if count == 1.0 {
                            w as f32
                        } else {
                            right as f32 - left as f32
                        },
                        height: if count == 1.0 {
                            h as f32
                        } else {
                            top as f32 - bottom as f32
                        },
                    },
                });
            }
        }
    }
    let outer = if stock.outline.is_empty() {
        vec![(
            ExtShape::Rectangle {
                x_min: low as f32,
                y_min: low as f32,
                width: width as f32,
                height: height as f32,
            },
            vec![],
        )]
    } else {
        outline
            .iter()
            .map(|p| {
                (
                    shape(&p.outer),
                    p.holes
                        .iter()
                        .map(|h| ExtQualityZone {
                            quality: 0,
                            shape: shape(h),
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .collect()
    };
    outer
        .into_iter()
        .map(|(shape, holes)| {
            let mut zones = zones.clone();
            zones.extend(holes);
            // A region's CDE must not receive hazards wholly outside its root.
            // Other remnant islands share the physical sheet, not this tree.
            let boundary = shape_bounds(&shape);
            zones.retain(|z| {
                let b = shape_bounds(&z.shape);
                b[0] < boundary[2] && b[2] > boundary[0] && b[1] < boundary[3] && b[3] > boundary[1]
            });
            importer.import_container(&ExtContainer {
                id: index as u64,
                shape,
                zones,
            })
        })
        .collect()
}

fn shape_bounds(shape: &ExtShape) -> [f32; 4] {
    match shape {
        ExtShape::Rectangle {
            x_min,
            y_min,
            width,
            height,
        } => [*x_min, *y_min, x_min + width, y_min + height],
        ExtShape::SimplePolygon(points) => points.0.iter().fold(
            [
                f32::INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
            ],
            |b, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)],
        ),
        _ => unreachable!("constructor supplies only rectangles and simple zones"),
    }
}

/// Candidate contacts between sampled vertices of the inflated collision shapes.
/// This finds interlocking positions with overlapping bounding boxes. Sampling
/// is capped regardless of polygon complexity and has its own integer stream,
/// so it never consumes the ordinary random-placement quota.
fn contact_positions(region: &Region, oriented: &SPolygon, random: &mut Random) -> Vec<(f32, f32)> {
    let incoming = contact_anchors(oriented);
    let placed = &region.contact_anchors;
    let pair_limit = if region.boxes.len() <= 4 { 1024 } else { 256 };
    let pairs = incoming.len() * placed.len();
    let count = pairs.min(pair_limit);
    let b = oriented.bbox();
    let n = region.nudge * 2.0;
    let mut positions = Vec::with_capacity(count * 8);
    for i in 0..count {
        let index = if pairs <= pair_limit {
            i
        } else {
            // One sample from each stratum includes every part of the list.
            (((i as f64 + f64::from(random.unit())) * pairs as f64 / count as f64) as usize)
                .min(pairs - 1)
        };
        let a = incoming[index % incoming.len()];
        let p = placed[index / incoming.len()];
        let x = p.0 - a.0 + b.x_min;
        let y = p.1 - a.1 + b.y_min;
        for (dx, dy) in [
            (n, 0.0),
            (-n, 0.0),
            (0.0, n),
            (0.0, -n),
            (n, n),
            (n, -n),
            (-n, n),
            (-n, -n),
        ] {
            positions.push((x + dx, y + dy));
        }
    }
    positions
}

fn contact_anchors(shape: &SPolygon) -> Vec<Point> {
    let v = shape.vertices();
    let b = shape.bbox();
    // Virtual bounding corners cover a rectangular insert meeting a concave
    // corner: coinciding two rounded vertices alone can still cross both walls.
    let mut anchors = vec![
        Point(b.x_min, b.y_min),
        Point(b.x_max, b.y_min),
        Point(b.x_min, b.y_max),
        Point(b.x_max, b.y_max),
    ];
    let orientation = v
        .iter()
        .zip(v.iter().cycle().skip(1))
        .take(v.len())
        .map(|(a, b)| a.0 * b.1 - a.1 * b.0)
        .sum::<f32>()
        .signum();
    let concave: Vec<_> = (0..v.len())
        .filter(|&i| {
            let a = v[(i + v.len() - 1) % v.len()];
            let p = v[i];
            let b = v[(i + 1) % v.len()];
            let x = (p.0 - a.0, p.1 - a.1);
            let y = (b.0 - p.0, b.1 - p.1);
            let scale = (x.0 * x.0 + x.1 * x.1).sqrt() * (y.0 * y.0 + y.1 * y.1).sqrt();
            (x.0 * y.1 - x.1 * y.0) * orientation < -0.000001 * scale
        })
        .map(|i| v[i])
        .collect();
    let count = concave.len().min(16);
    anchors.extend((0..count).map(|i| concave[i * concave.len() / count]));
    let count = v.len().min(16);
    anchors.extend((0..count).map(|i| v[i * v.len() / count]));
    anchors
}

fn search(
    region: &Region,
    item: &Item,
    part: &Part,
    orientations: &[f64],
    options: Options,
    state: &mut SearchState<'_, '_>,
) -> Result<Option<Candidate>> {
    search_bounded(region, item, part, orientations, options, state, None, None)
}

/// A relocation need not test positions that cannot improve its incumbent.
/// Generate random candidates first so pruning does not change the stream.
/// `orientations` are the part's construction angles in degrees. Positions in
/// `blocked` count as checks, so a work budget buys the same search, but are not
/// tested again.
#[allow(clippy::too_many_arguments)]
fn search_bounded(
    region: &Region,
    item: &Item,
    part: &Part,
    orientations: &[f64],
    options: Options,
    state: &mut SearchState<'_, '_>,
    ceiling: Option<(f32, f32)>, // strict cost ceiling, inclusive top edge
    mut blocked: Option<&mut Blocked>,
) -> Result<Option<Candidate>> {
    let cde = region.layout.cde();
    let sheet = region.search_bounds;
    let nudge = region.nudge;
    let mut buffer = item.shape_cd().as_ref().clone();
    let mut best: Option<Candidate> = None;
    let mut orientations: Vec<_> = orientations.iter().copied().enumerate().collect();
    if let Some(random) = &mut state.angle_random {
        for index in (1..orientations.len()).rev() {
            let other = (random.unit() * (index + 1) as f32) as usize;
            orientations.swap(index, other);
        }
    }
    for (turn, degrees) in orientations {
        state.control.checkpoint()?;
        let angle = degrees.to_radians();
        for mirrored in [false, true]
            .into_iter()
            .take(if part.allow_mirror { 2 } else { 1 })
        {
            let (rotation, bounds) = orient(item, angle, mirrored, &mut buffer);
            let width = bounds.x_max - bounds.x_min;
            let height = bounds.y_max - bounds.y_min;
            let Some([min_x, min_y, max_x, max_y]) = corners(sheet, nudge, width, height) else {
                continue;
            };
            let mut positions = vec![(min_x, min_y), (max_x, min_y), (min_x, max_y)];
            for b in &region.boxes {
                positions.extend([
                    (b[2] + nudge, min_y),
                    (min_x, b[3] + nudge),
                    (b[2] + nudge, b[1]),
                    (b[0], b[3] + nudge),
                ]);
                if state.right {
                    positions.extend([
                        (b[0] - width - nudge, min_y),
                        (max_x, b[3] + nudge),
                        (b[0] - width - nudge, b[1]),
                        (b[2] - width, b[3] + nudge),
                    ]);
                }
            }
            // The positions up to here are the same for every copy of the part.
            let fixed = positions.len();
            let turn = 2 * turn + usize::from(mirrored);
            if state.contacts {
                positions.extend(contact_positions(
                    region,
                    &buffer,
                    &mut state.contact_random,
                ));
            }
            positions.extend((0..options.random_samples).map(|_| {
                (
                    min_x + state.random.unit() * (max_x - min_x),
                    min_y + state.random.unit() * (max_y - min_y),
                )
            }));
            // Generate the complete random stream before pruning. Stable cost
            // order preserves the original first-candidate tie rule, but lets
            // us stop at the cheapest feasible placement for this orientation.
            let mut ranked: Vec<_> = positions
                .into_iter()
                .enumerate()
                .filter(|&(_, (x, y))| x >= min_x && y >= min_y && x <= max_x && y <= max_y)
                .map(|(i, (x, y))| (x, y, state.cost([x, y, x + width, y + height]), i))
                .filter(|&(_, y, cost, _)| {
                    ceiling
                        .is_none_or(|(max_cost, max_top)| cost < max_cost && y + height <= max_top)
                })
                .collect();
            ranked.sort_by(|a, b| a.2.total_cmp(&b.2));
            ranked.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
            for (x, y, cost, position) in ranked {
                if best.as_ref().is_some_and(|b| cost >= b.cost) {
                    break;
                }
                let internal = DTransformation::new(rotation, (x - bounds.x_min, y - bounds.y_min))
                    .with_reflection(mirrored);
                state.before_collision()?;
                let known = blocked.as_ref().is_some_and(|b| b.has(turn, position));
                if known && !cfg!(debug_assertions) {
                    continue;
                }
                let transform = internal.compose();
                let collides = if cde.detect_surrogate_collision(
                    item.shape_cd().surrogate(),
                    &transform,
                    &NoFilter,
                ) {
                    // Only debug builds get here for a known position.
                    state.surrogate_rejections += u64::from(!known);
                    true
                } else {
                    buffer.transform_from(item.shape_cd(), &transform);
                    cde.detect_poly_collision(&buffer, &NoFilter)
                };
                debug_assert!(collides || !known, "a blocked position came free");
                if collides {
                    if position < fixed
                        && let Some(blocked) = blocked.as_deref_mut()
                    {
                        blocked.add(turn, position);
                    }
                    continue;
                }
                let (cx, cy) = item.shape_orig().pre_transform.translation();
                let (tx, ty) = internal.translation();
                let (s, c) = angle.sin_cos();
                let cx = f64::from(cx) * if mirrored { -1.0 } else { 1.0 };
                let cy = f64::from(cy);
                best = Some(Candidate {
                    internal,
                    external: RigidTransform {
                        translation: [
                            f64::from(tx) + c * cx - s * cy,
                            f64::from(ty) + s * cx + c * cy,
                        ],
                        rotation_radians: angle,
                        mirrored,
                    },
                    bounds: [x, y, x + width, y + height],
                    cost,
                });
                break;
            }
        }
        // At an empty region, keep the first feasible shuffled orientation.
        // Otherwise small trig rounding differences would consistently select
        // the same angle again. Later parts still compare every allowed angle.
        if state.angle_random.is_some() && region.boxes.is_empty() && best.is_some() {
            break;
        }
    }
    Ok(best)
}

/// A bounded pattern search from a known feasible position. It only translates;
/// exact list/step angles and reflection permissions stay unchanged. Each level
/// halves the step and admits at most 16 improvements, so even tiny source units
/// cannot turn refinement into an unbounded loop.
fn refine_translation(
    region: &Region,
    item: &Item,
    mut candidate: Candidate,
    state: &mut SearchState<'_, '_>,
) -> Result<Candidate> {
    let cde = region.layout.cde();
    let mut buffer = item.shape_cd().as_ref().clone();
    let mut step_x = (candidate.bounds[2] - candidate.bounds[0]) / 4.0;
    let mut step_y = (candidate.bounds[3] - candidate.bounds[1]) / 4.0;
    let limits = region.search_bounds;
    for _ in 0..10 {
        state.control.checkpoint()?;
        if step_x.max(step_y) < region.nudge {
            break;
        }
        for _ in 0..16 {
            let mut moved = false;
            for (mut dx, dy) in [
                (0.0, -step_y),
                (-step_x, 0.0),
                (-step_x, -step_y),
                (step_x, -step_y),
                (2.0 * step_x, -step_y),
                (4.0 * step_x, -step_y),
                (step_x, -2.0 * step_y),
                (step_x, -4.0 * step_y),
            ] {
                if state.right {
                    dx = -dx;
                }
                let old = candidate.internal.translation();
                let translation = (old.0 + dx, old.1 + dy);
                if translation == old {
                    continue;
                }
                let transform = DTransformation::new(candidate.internal.rotation(), translation)
                    .with_reflection(candidate.external.mirrored);
                let composed = transform.compose();
                buffer.transform_from(item.shape_cd(), &composed);
                let b = buffer.bbox();
                let cost = state.cost([b.x_min, b.y_min, b.x_max, b.y_max]);
                if cost >= candidate.cost
                    || b.x_min < limits[0] + region.nudge
                    || b.y_min < limits[1] + region.nudge
                    || b.x_max > limits[2] - region.nudge
                    || b.y_max > limits[3] - region.nudge
                {
                    continue;
                }
                state.before_collision()?;
                if cde.detect_surrogate_collision(item.shape_cd().surrogate(), &composed, &NoFilter)
                {
                    state.surrogate_rejections += 1;
                    continue;
                }
                if cde.detect_poly_collision(&buffer, &NoFilter) {
                    continue;
                }
                // Match the actual rounded internal displacement in f64. Using
                // the requested step would accumulate source/proxy drift.
                candidate.external.translation[0] += f64::from(translation.0) - f64::from(old.0);
                candidate.external.translation[1] += f64::from(translation.1) - f64::from(old.1);
                candidate.internal = transform;
                candidate.bounds = [b.x_min, b.y_min, b.x_max, b.y_max];
                candidate.cost = cost;
                moved = true;
                break;
            }
            if !moved {
                break;
            }
        }
        step_x *= 0.5;
        step_y *= 0.5;
    }
    Ok(candidate)
}

/// A deterministic constructive candidate. A failed construction does not prove
/// infeasibility: filled holes/hulls and a finite placement search lose options.
pub fn construct(job: &Job, options: Options) -> Result<Construction> {
    PreparedJob::new(job)?.construct(options)
}

/// Geometry prepared once for construction, repair and repeated search passes.
/// Only search state is recreated; source polygons and collision proxies persist.
pub struct PreparedJob<'a> {
    job: &'a Job,
    material: Option<&'a crate::scoring::MaterialAreas>,
    items: Vec<Arc<Item>>,
    containers: Vec<Vec<Container>>,
    guard: f64,
    separation: f64,
    /// How far sheet walls and margin zones lie outside the sheet's edges
    /// (inside them when negative).
    edge_slack: f64,
    notes: Vec<String>,
    /// Per part, the free-rotation angles at which it fits, scanned on first need.
    fitting: Vec<OnceLock<Fitting>>,
    /// Whether free parts that fit at no grid angle get the scanned angles.
    scan: bool,
}

impl<'a> PreparedJob<'a> {
    pub fn new(job: &'a Job) -> Result<Self> {
        Self::new_controlled(job, &mut Control::unlimited())
    }

    /// Prepare the geometry with cooperative deadline and cancellation checks.
    pub fn new_controlled(job: &'a Job, control: &mut Control<'_>) -> Result<Self> {
        Self::new_controlled_scored(job, None, control)
    }

    pub(crate) fn new_controlled_scored(
        job: &'a Job,
        material: Option<&'a crate::scoring::MaterialAreas>,
        control: &mut Control<'_>,
    ) -> Result<Self> {
        control.checkpoint()?;
        let layout = Layout {
            version: 1,
            units: job.units,
            sheets: vec![],
            placements: vec![],
        };
        // Existing independent model owns schema validation until public job types
        // are extracted. Collision decisions below never call that checker.
        let preflight = nestbolt_validator::job::validate(job, &layout)?;
        ensure!(
            preflight.violations.iter().all(|v| v.code == "quantity"),
            "invalid source job"
        );
        // Final validity is still checked independently.
        let guard = conversion_guard(job);
        // Covers f32 rounding, jagua's inscribed round joins and its short-edge
        // removal before allowing contact placements. Sheet walls, margin zones
        // and drawn edges move by the edge slack, so parts keep the edge clearance from
        // the usable sheet edges and the part clearance from each other.
        let edge_slack = edge_slack(job);
        let separation = grown_engine_separation(job, job.clearance, edge_slack);
        let importer = Importer::new(
            CDEConfig {
                item_surrogate_config: SPSurrogateConfig {
                    n_pole_limits: [(1, 0.0), (1, 0.75), (1, 0.90)],
                    ff_pole_area_ratio: 1.0,
                },
            },
            None,
            None,
        )
        .with_min_item_separation(separation as f32)?;
        let mut notes = vec![format!(
            "Conservative separation {separation}; requested part gap {}, edge gap {}. No placement inside holes yet.",
            job.clearance, job.edge_clearance
        )];
        let mut items: Vec<Arc<Item>> = Vec::new();
        for (index, part) in job.parts.iter().enumerate() {
            control.checkpoint()?;
            let multipart = part.geometry.len() > 1;
            let points = proxy_points(part);
            if multipart || part.geometry.iter().any(|p| !p.holes.is_empty()) {
                notes.push(format!(
                    "{}: {}",
                    part.id,
                    if multipart {
                        "one hull around all rigid components"
                    } else {
                        "outer contour with holes reserved"
                    }
                ));
            }
            let external = ExtItem {
                id: index as u64,
                shape: shape(&points),
                orientation: ExtOrientation {
                    rotation: ExtRotation::Continuous {},
                    reflection_axes: vec![90.0],
                },
                min_quality: None,
            };
            items.push(
                importer
                    .import_item(&external, index)
                    .with_context(|| format!("collision proxy for {}", part.id))?,
            );
        }
        let containers: Vec<_> = job
            .stocks
            .iter()
            .enumerate()
            .map(|(i, s)| {
                control.checkpoint()?;
                if s.count == Some(0) || is_closed_in(s, edge_slack, separation) {
                    Ok(Vec::new())
                } else {
                    container_regions(s, job.units, i, &importer, edge_slack, separation)
                }
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            job,
            material,
            fitting: items.iter().map(|_| OnceLock::new()).collect(),
            scan: true,
            items,
            containers,
            guard,
            separation,
            edge_slack,
            notes,
        })
    }

    /// Construct free parts at their grid angles only, as without the scan, for
    /// a sub-job whose one stock size a part may fit only between quarter turns
    /// while it fits another size of the whole job at one.
    pub(crate) fn grid_only(&mut self) {
        self.scan = false;
    }

    /// Fail with [`Unfit`] when a part's collision outline fits no stock region
    /// at any of its construction angles. Fill modes leave such parts out.
    /// [`crate::sheets::optimize`] may still place the original geometry with
    /// the rectangle packer. Calling this check first would skip that fallback.
    /// The test uses the constructor's conservative outlines, separation and
    /// search bounds, so it keeps the edge spacing from the usable sheet edges,
    /// plus a rounding guard, and the larger spacing from a remnant's own edges.
    /// A free part fits if it fits at a grid angle or at an angle the scan finds,
    /// and is named only when the scan rules out every angle; a fit narrower than
    /// f32 can resolve is left to the search. Parts that pass may still fail to
    /// fit around defects or inside a remnant's outline.
    pub fn ensure_parts_fit(&self, options: Options) -> Result<()> {
        self.ensure_parts_fit_controlled(options, &mut Control::unlimited())
    }

    /// Check the fit with the same interruption policy as the calling search.
    pub fn ensure_parts_fit_controlled(
        &self,
        options: Options,
        control: &mut Control<'_>,
    ) -> Result<()> {
        ensure!(options.valid_budget(), "invalid construction work budget");
        for (index, part) in self.job.parts.iter().enumerate() {
            control.checkpoint()?;
            if part.quantity == 0 {
                continue;
            }
            if self.any_angle_fits(index, &angles(part, options)?, control)?
                || matches!(part.rotations, Rotations::Free) && !self.fitting(index, control)?.unfit
            {
                continue;
            }
            return Err(Unfit {
                part: part.id.clone(),
            }
            .into());
        }
        Ok(())
    }

    /// A region's search bounds: its deflated container inside the stock margins,
    /// both moved by the edge slack.
    fn search_bounds(&self, stock: usize, container: &Container) -> [f32; 4] {
        let b = container.outer_cd().bbox();
        let s = &self.job.stocks[stock];
        let half = self.separation / 2.0;
        let grow = self.edge_slack;
        [
            b.x_min.max((s.margins.left + half - grow) as f32),
            b.y_min.max((s.margins.bottom + half - grow) as f32),
            b.x_max
                .min((s.width - s.margins.right - half + grow) as f32),
            b.y_max.min((s.height - s.margins.top - half + grow) as f32),
        ]
    }

    /// Whether a part's collision outline at `degrees`, unmirrored or (when
    /// allowed) mirrored, fits the search bounds of an empty stock region: the
    /// bounding-box test `search_bounded` makes before trying any position.
    fn fits(&self, part: usize, degrees: f64, buffer: &mut SPolygon) -> bool {
        self.fit(part, degrees, buffer).0
    }

    fn any_angle_fits(
        &self,
        part: usize,
        angles: &[f64],
        control: &mut Control<'_>,
    ) -> Result<bool> {
        let mut buffer = self.items[part].shape_cd().as_ref().clone();
        for chunk in angles.chunks(64) {
            control.checkpoint()?;
            if chunk
                .iter()
                .any(|&angle| self.fits(part, angle, &mut buffer))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// [`Self::fits`], and by how much the turned bounding box overhangs the
    /// roomiest region (negative with room to spare): the larger of its width's
    /// and height's overhangs, the smallest over regions and mirrorings.
    fn fit(&self, part: usize, degrees: f64, buffer: &mut SPolygon) -> (bool, f64) {
        let mirrors = if self.job.parts[part].allow_mirror {
            2
        } else {
            1
        };
        let nudge = self.guard as f32;
        let room = |low: f32, high: f32| f64::from(high) - f64::from(low) - 2.0 * f64::from(nudge);
        let mut fits = false;
        let mut overhang = f64::INFINITY;
        for mirrored in [false, true].into_iter().take(mirrors) {
            let (_, b) = orient(&self.items[part], degrees.to_radians(), mirrored, buffer);
            let (width, height) = (b.x_max - b.x_min, b.y_max - b.y_min);
            for (stock, regions) in self.containers.iter().enumerate() {
                for container in regions {
                    let bounds = self.search_bounds(stock, container);
                    fits |= corners(bounds, nudge, width, height).is_some();
                    overhang = overhang.min(
                        (f64::from(width) - room(bounds[0], bounds[2]))
                            .max(f64::from(height) - room(bounds[1], bounds[3])),
                    );
                }
            }
        }
        (fits, overhang)
    }

    /// A part's construction angles in degrees: its list or step, or the
    /// free-rotation grid. A free part that fits no stock region at any grid
    /// angle also gets the angles at which it fits (`fitting`), unless the job
    /// is grid-only; parts that fit at a grid angle keep exactly the grid, and
    /// with it their layouts.
    fn construction_angles(
        &self,
        part: usize,
        options: Options,
        control: &mut Control<'_>,
    ) -> Result<Vec<f64>> {
        let mut list = angles(&self.job.parts[part], options)?;
        if self.scan
            && matches!(self.job.parts[part].rotations, Rotations::Free)
            && !self.any_angle_fits(part, &list, control)?
        {
            list.extend_from_slice(&self.fitting(part, control)?.angles);
        }
        Ok(list)
    }

    /// The free-rotation angles at which a part fits some stock region: the
    /// middle step of each run of fitting steps in a 0.1-degree scan, widest run
    /// first and at most four. Each passes `search_bounded`'s bounding-box test
    /// as far from where the part stops fitting as the scan allows, since jagua
    /// works in f32. Only parts that fail at 0 degrees, a grid angle, are
    /// scanned, so no run wraps. When no step fits, [`Self::refine`] looks
    /// between the steps. Scanned once per prepared job.
    fn fitting(&self, part: usize, control: &mut Control<'_>) -> Result<&Fitting> {
        if let Some(fitting) = self.fitting[part].get() {
            return Ok(fitting);
        }
        let degrees = |step: u32| f64::from(step) * 360.0 / f64::from(FIT_SCAN_STEPS);
        let mut buffer = self.items[part].shape_cd().as_ref().clone();
        let mut overhangs = Vec::with_capacity(FIT_SCAN_STEPS as usize);
        let mut runs: Vec<(u32, u32)> = vec![];
        let mut start = None;
        for step in 0..=FIT_SCAN_STEPS {
            if step % 360 == 0 {
                control.checkpoint()?;
            }
            let fits = step < FIT_SCAN_STEPS && {
                let (fits, overhang) = self.fit(part, degrees(step), &mut buffer);
                overhangs.push(overhang);
                fits
            };
            match (fits, start) {
                (true, None) => start = Some(step),
                (false, Some(first)) => {
                    runs.push((first, step - first));
                    start = None;
                }
                _ => {}
            }
        }
        let fitting = if runs.is_empty() {
            self.refine(part, &overhangs, control)?
        } else {
            runs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            Fitting {
                angles: runs
                    .iter()
                    .take(FIT_ANGLES)
                    .map(|&(first, length)| degrees(first + (length - 1) / 2))
                    .collect(),
                unfit: false,
            }
        };
        Ok(self.fitting[part].get_or_init(|| fitting))
    }

    /// Look for fitting angles between the scan's steps, given each step's
    /// overhang. The overhang changes with the angle by at most twice the
    /// outline's largest distance from its bounding box's centre per radian,
    /// so a gap between steps whose ends overhang by more than that allows
    /// (plus f32 rounding) has no fitting angle. Other gaps are bisected until a
    /// test fits or they are excluded. For each gap that fits, the middle of
    /// its fitting range, widest first and at most four; with none, the part is
    /// unfit only if every gap was excluded within the resolution and test limit.
    fn refine(&self, part: usize, overhangs: &[f64], control: &mut Control<'_>) -> Result<Fitting> {
        let shape = self.items[part].shape_cd();
        let b = shape.bbox();
        let centre = (
            (f64::from(b.x_min) + f64::from(b.x_max)) / 2.0,
            (f64::from(b.y_min) + f64::from(b.y_max)) / 2.0,
        );
        let mut radius: f64 = 0.0;
        let mut extent: f64 = 0.0;
        for p in shape.vertices() {
            let (x, y) = (f64::from(p.0), f64::from(p.1));
            radius = radius.max((x - centre.0).hypot(y - centre.1));
            extent = extent.max(x.hypot(y));
        }
        for (stock, regions) in self.containers.iter().enumerate() {
            for container in regions {
                for bound in self.search_bounds(stock, container) {
                    extent = extent.max(f64::from(bound.abs()));
                }
            }
        }
        // Per degree; and the f32 error in the turned outline, the region
        // bounds and the angle itself.
        let slope = 2.0 * radius * std::f64::consts::PI / 180.0;
        let tolerance =
            64.0 * f64::from(f32::EPSILON) * extent + 2.0 * radius * FIT_RESOLUTION_RADIANS;
        let resolution = FIT_RESOLUTION_RADIANS.to_degrees();
        let mut buffer = shape.as_ref().clone();
        let tests = std::cell::Cell::new(0_u32);
        let mut test = |degrees: f64| -> Result<(bool, f64)> {
            tests.set(tests.get() + 1);
            if tests.get().is_multiple_of(360) {
                control.checkpoint()?;
            }
            Ok(self.fit(part, degrees, &mut buffer))
        };
        let step = 360.0 / f64::from(FIT_SCAN_STEPS);
        let mut windows: Vec<(f64, f64)> = vec![]; // (width, middle)
        let mut open = false;
        for (index, &first) in overhangs.iter().enumerate() {
            let last = overhangs[(index + 1) % overhangs.len()];
            let mut gaps = vec![(index as f64 * step, first, (index + 1) as f64 * step, last)];
            while let Some((low, at_low, high, at_high)) = gaps.pop() {
                if (at_low + at_high) / 2.0 - slope * (high - low) / 2.0 > tolerance {
                    continue;
                }
                if high - low < resolution || tests.get() >= FIT_REFINE_TESTS {
                    open = true;
                    continue;
                }
                let middle = (low + high) / 2.0;
                let (fits, at_middle) = test(middle)?;
                if !fits {
                    gaps.push((middle, at_middle, high, at_high));
                    gaps.push((low, at_low, middle, at_middle));
                    continue;
                }
                // The fitting range around `middle`, to the resolution.
                let (mut out, mut start) = (low, middle);
                while start - out > resolution {
                    let probe = (out + start) / 2.0;
                    if test(probe)?.0 {
                        start = probe;
                    } else {
                        out = probe;
                    }
                }
                let (mut end, mut out) = (middle, high);
                while out - end > resolution {
                    let probe = (end + out) / 2.0;
                    if test(probe)?.0 {
                        end = probe;
                    } else {
                        out = probe;
                    }
                }
                let centre = (start + end) / 2.0;
                let centre = if test(centre)?.0 { centre } else { middle };
                windows.push((end - start, centre));
                break;
            }
        }
        windows.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.total_cmp(&b.1)));
        Ok(Fitting {
            unfit: windows.is_empty() && !open,
            angles: windows
                .iter()
                .take(FIT_ANGLES)
                .map(|&(_, middle)| middle)
                .collect(),
        })
    }

    pub fn construct(&self, options: Options) -> Result<Construction> {
        self.construct_ordered(
            options,
            None,
            None,
            Refinement::None,
            &mut Control::unlimited(),
        )
    }

    /// Construct with bounded translation refinement of each feasible placement.
    pub fn construct_refined(&self, options: Options) -> Result<Construction> {
        self.construct_ordered(
            options,
            None,
            None,
            Refinement::Translation,
            &mut Control::unlimited(),
        )
    }

    /// Include bounded outline-contact candidates before refining translations.
    pub fn construct_with_contacts(&self, options: Options) -> Result<Construction> {
        self.construct_ordered(
            options,
            None,
            None,
            Refinement::Contacts,
            &mut Control::unlimited(),
        )
    }

    fn open_sheet(&self, stock: usize) -> OpenSheet {
        OpenSheet {
            stock,
            regions: self.containers[stock]
                .iter()
                .cloned()
                .map(|c| {
                    let search_bounds = self.search_bounds(stock, &c);
                    Region {
                        nudge: self.guard as f32,
                        search_bounds,
                        layout: SearchLayout::new(c),
                        boxes: vec![],
                        contact_anchors: vec![],
                    }
                })
                .collect(),
        }
    }

    pub(crate) fn construct_ordered(
        &self,
        options: Options,
        copy_order: Option<&[(usize, u32)]>,
        max_sheets: Option<usize>,
        refinement: Refinement,
        control: &mut Control<'_>,
    ) -> Result<Construction> {
        let memory = Memory::new(Memory::LIMIT);
        self.construct_remembering(options, copy_order, max_sheets, refinement, memory, control)
    }

    fn construct_remembering(
        &self,
        options: Options,
        copy_order: Option<&[(usize, u32)]>,
        max_sheets: Option<usize>,
        refinement: Refinement,
        mut memory: Memory,
        control: &mut Control<'_>,
    ) -> Result<Construction> {
        ensure!(options.valid_budget(), "invalid construction work budget");
        let job = self.job;
        let items = &self.items;
        let mut layout = Layout {
            version: 1,
            units: job.units,
            sheets: vec![],
            placements: vec![],
        };
        let mut order: Vec<_> = (0..items.len()).collect();
        let area = |index: usize| {
            self.material.map_or_else(
                || f64::from(items[index].area()),
                |m| m.area(&job.parts[index].id),
            )
        };
        order.sort_by(|&a, &b| {
            let priority = if job.mode == Mode::FillPriority {
                job.parts[b].priority.total_cmp(&job.parts[a].priority)
            } else {
                std::cmp::Ordering::Equal
            };
            priority.then(area(b).total_cmp(&area(a))).then(a.cmp(&b))
        });
        let mut copies: Vec<_> = order
            .into_iter()
            .flat_map(|index| (0..job.parts[index].quantity).map(move |copy| (index, copy)))
            .collect();
        if let Some(requested) = copy_order {
            let unique: std::collections::BTreeSet<_> = requested.iter().copied().collect();
            ensure!(
                requested.len() == copies.len()
                    && unique.len() == copies.len()
                    && unique.iter().all(|&(index, copy)| {
                        job.parts
                            .get(index)
                            .is_some_and(|part| copy < part.quantity)
                    }),
                "search order must contain every requested part copy exactly once"
            );
            copies = requested.to_vec();
        }
        let mut stock_order: Vec<_> = (0..job.stocks.len()).collect();
        stock_order.sort_by(|&a, &b| {
            (job.stocks[a].width * job.stocks[a].height)
                .total_cmp(&(job.stocks[b].width * job.stocks[b].height))
                .then(a.cmp(&b))
        });
        let mut open: Vec<OpenSheet> = vec![];
        let mut stock_used = vec![0_u32; job.stocks.len()];
        let contacts = matches!(
            refinement,
            Refinement::Contacts | Refinement::Diversified { .. }
        );
        let mut previous_part = None;
        let mut orientations = Vec::new();
        let mut copies_left: Vec<_> = job.parts.iter().map(|p| p.quantity).collect();
        let mut state = SearchState::new(options.seed, contacts, control);
        if let Refinement::Diversified { right } = refinement {
            state.right = right;
            state.angle_random = Some(Random(options.seed ^ 0xe7037ed1a0b428db));
        }
        for (index, copy) in copies {
            state.control.checkpoint()?;
            if previous_part != Some(index) {
                orientations = self.construction_angles(index, options, state.control)?;
                previous_part = Some(index);
            }
            let mut found = None;
            for (sheet_index, sheet) in open.iter().enumerate() {
                for (region_index, region) in sheet.regions.iter().enumerate() {
                    let key = (index, sheet_index, region_index);
                    let mut blocked = (job.parts[index].quantity > 1).then(|| memory.take(key));
                    let candidate = search_bounded(
                        region,
                        &items[index],
                        &job.parts[index],
                        &orientations,
                        options,
                        &mut state,
                        None,
                        blocked.as_mut(),
                    )?;
                    if let Some(blocked) = blocked {
                        memory.put(key, blocked);
                    }
                    if let Some(candidate) = candidate {
                        found = Some((sheet_index, region_index, candidate));
                        break;
                    }
                }
                if found.is_some() {
                    break;
                }
            }
            if found.is_none() && max_sheets.is_none_or(|limit| open.len() < limit) {
                for &stock in &stock_order {
                    if job.stocks[stock]
                        .count
                        .is_some_and(|limit| stock_used[stock] >= limit)
                    {
                        continue;
                    }
                    let sheet = self.open_sheet(stock);
                    for (region_index, region) in sheet.regions.iter().enumerate() {
                        if let Some(candidate) = search(
                            region,
                            &items[index],
                            &job.parts[index],
                            &orientations,
                            options,
                            &mut state,
                        )? {
                            found = Some((open.len(), region_index, candidate));
                            break;
                        }
                    }
                    if found.is_some() {
                        layout.sheets.push(Sheet {
                            id: format!("sheet-{}", open.len()),
                            stock_id: job.stocks[stock].id.clone(),
                        });
                        stock_used[stock] += 1;
                        open.push(sheet);
                        break;
                    }
                }
            }
            if let Some((sheet, region, mut candidate)) = found {
                let active = &mut open[sheet].regions[region];
                if refinement != Refinement::None {
                    candidate = refine_translation(active, &items[index], candidate, &mut state)?;
                }
                let key = active.layout.place_item(&items[index], candidate.internal);
                if contacts {
                    active
                        .contact_anchors
                        .extend(contact_anchors(active.layout.placed_items()[key].shape()));
                }
                active.boxes.push(candidate.bounds);
                layout.placements.push(Placement {
                    part_id: job.parts[index].id.clone(),
                    copy_index: copy,
                    sheet_id: layout.sheets[sheet].id.clone(),
                    transform: candidate.external,
                });
            } else if max_sheets.is_some() && job.mode == Mode::All {
                // A capped reconstruction does not retry missing copies. Stop
                // this failed sheet-removal trial; fill mode must keep looking
                // for later parts that may still fit.
                break;
            }
            copies_left[index] -= 1;
            if copies_left[index] == 0 {
                memory.forget(index);
            }
        }
        let unplaced =
            job.parts.iter().map(|p| p.quantity).sum::<u32>() - layout.placements.len() as u32;
        let final_check = nestbolt_validator::job::validate(job, &layout)?;
        check_trial(&final_check, true, "construction")?;
        // Keep stock identity checked here as well as in the final independent pass.
        debug_assert!(
            open.iter()
                .enumerate()
                .all(|(i, s)| layout.sheets[i].stock_id == job.stocks[s.stock].id)
        );
        Ok(Construction {
            algorithm: match refinement {
                Refinement::None => "nestbolt-construct-v3",
                Refinement::Translation => "nestbolt-construct-refined-v1",
                Refinement::Contacts => "nestbolt-construct-refined-v2",
                Refinement::Diversified { .. } => "nestbolt-construct-diverse-v1",
            },
            seed: options.seed,
            collision_checks: state.checks,
            surrogate_rejections: state.surrogate_rejections,
            proxy_notes: self.notes.clone(),
            complete: unplaced == 0 || job.mode != Mode::All,
            unplaced,
            layout,
        })
    }
}

#[cfg(test)]
mod fit_tests {
    use super::*;
    use nestbolt_validator::{
        Polygon, Units,
        job::{Margins, rectangle},
    };

    /// One free part on one sheet without margins, 1 mm part spacing and no
    /// edge spacing.
    fn single(outline: Polygon, allow_mirror: bool, width: f64, height: f64) -> Job {
        Job {
            version: 1,
            name: "fit test".into(),
            units: Units::Mm,
            parts: vec![Part {
                id: "part".into(),
                quantity: 1,
                geometry: vec![outline],
                rotations: Rotations::Free,
                allow_mirror,
                priority: 1.0,
            }],
            stocks: vec![Stock {
                id: "sheet".into(),
                width,
                height,
                count: None,
                margins: Margins::default(),
                outline: vec![],
                defects: vec![],
            }],
            clearance: 1.0,
            edge_clearance: 0.0,
            mode: Mode::All,
        }
    }

    /// The angles the scan added to the grid of four quarter turns.
    fn scanned(prepared: &PreparedJob<'_>) -> Vec<f64> {
        let angles = prepared
            .construction_angles(0, Options::default(), &mut Control::unlimited())
            .unwrap();
        assert_eq!(angles[..4], [0.0, 90.0, 180.0, 270.0]);
        angles[4..].to_vec()
    }

    #[test]
    fn walls_and_margins_move_by_the_part_spacing_less_the_edge_spacing() {
        // Moved by the part spacing less the edge spacing (inwards when the
        // edge spacing is the larger), the walls and margin zones that keep
        // the part spacing leave the edge spacing to the usable edges. With
        // equal spacings nothing moves, and bounds and separation are exactly
        // as before.
        let mut source = single(rectangle(0.0, 0.0, 10.0, 10.0), false, 100.0, 80.0);
        source.stocks[0].margins = Margins {
            left: 1.0,
            right: 2.0,
            bottom: 3.0,
            top: 4.0,
        };
        for (clearance, edge, slack) in [
            (1.0, 0.0, 1.0),
            (1.0, 0.25, 0.75),
            (1.0, 1.0, 0.0),
            (0.5, 2.0, -1.5),
        ] {
            source.clearance = clearance;
            source.edge_clearance = edge;
            let prepared = PreparedJob::new(&source).unwrap();
            assert_eq!(prepared.edge_slack, slack);
            let half = prepared.separation / 2.0;
            let bounds = prepared.search_bounds(0, &prepared.containers[0][0]);
            assert_eq!(
                bounds,
                [
                    (1.0 + half - slack) as f32,
                    (3.0 + half - slack) as f32,
                    (100.0 - 2.0 - half + slack) as f32,
                    (80.0 - 4.0 - half + slack) as f32,
                ],
                "{clearance} {edge}"
            );
            // The separation keeps the part spacing; the moved walls only
            // change its short-edge allowance.
            let unmoved = engine_separation(&source, clearance);
            if slack == 0.0 {
                assert_eq!(prepared.separation, unmoved);
            } else {
                assert!((prepared.separation - unmoved).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn a_leftover_keeps_the_edge_spacing_from_its_own_edges_only() {
        // Drawn edges move in by the edge spacing less the part spacing, so 20
        // squares fit an L that has no room for them 8 mm apart. Its narrow neck
        // splits; both halves stay in use. The defect keeps its distance too.
        let mut source = single(rectangle(0.0, 0.0, 20.0, 20.0), false, 200.0, 100.0);
        source.parts[0].rotations = Rotations::List { degrees: vec![0.0] };
        source.stocks[0].count = Some(1);
        source.clearance = 1.0;
        source.edge_clearance = 8.0;
        source.stocks[0].outline = vec![Polygon {
            outer: vec![
                [0.0, 0.0],
                [80.0, 0.0],
                [80.0, 40.0],
                [120.0, 40.0],
                [120.0, 0.0],
                [200.0, 0.0],
                [200.0, 100.0],
                [120.0, 100.0],
                [120.0, 50.0],
                [80.0, 50.0],
                [80.0, 100.0],
                [0.0, 100.0],
            ],
            holes: vec![],
        }];
        source.parts[0].quantity = 18;
        let check = |source: &Job| {
            let prepared = PreparedJob::new(source).unwrap();
            assert_eq!(prepared.separation, {
                let grow = source.clearance - source.edge_clearance;
                grown_engine_separation(source, source.clearance, grow)
            });
            let result = prepared.construct(Options::default()).unwrap();
            let report = nestbolt_validator::job::validate(source, &result.layout).unwrap();
            assert!(!report.violations.iter().any(|v| v.code != "quantity"));
            (prepared.containers[0].len(), result.complete)
        };
        assert_eq!(check(&source), (2, true));
        source.stocks[0].defects = vec![rectangle(30.0, 40.0, 5.0, 5.0)];
        assert_eq!(check(&source), (2, false));
        source.parts[0].quantity = 10;
        assert_eq!(check(&source), (2, true));
        // Nothing is left of a piece narrower than twice the edge spacing.
        source.stocks[0].defects.clear();
        source.edge_clearance = 51.0;
        assert!(PreparedJob::new(&source).unwrap().containers[0].is_empty());
    }

    #[test]
    fn a_size_closed_in_by_the_edge_spacing_takes_no_parts() {
        // A 3 m offcut about as narrow as twice the 5 mm edge spacing: its
        // walls close in to nothing or to a sliver jagua would reduce to a
        // line. Below the cutoff (about 10.13 mm) the size has no region;
        // above it its region is too narrow for the squares, which go on the
        // 100 mm sheet.
        for step in (0..=500).step_by(5) {
            let mut source = single(rectangle(0.0, 0.0, 20.0, 20.0), false, 100.0, 100.0);
            source.parts[0].quantity = 2;
            source.parts[0].rotations = Rotations::List { degrees: vec![0.0] };
            source.clearance = 0.0;
            source.edge_clearance = 5.0;
            let mut offcut = source.stocks[0].clone();
            offcut.id = "offcut".into();
            (offcut.width, offcut.height) = (9.9 + f64::from(step) * 0.001, 3000.0);
            offcut.count = Some(1);
            source.stocks.insert(0, offcut);
            let prepared = PreparedJob::new(&source).unwrap();
            prepared.ensure_parts_fit(Options::default()).unwrap();
            let construction = prepared.construct(Options::default()).unwrap();
            assert!(construction.complete, "offcut width step {step}");
        }
    }

    #[test]
    fn a_narrow_size_just_above_the_cutoff_takes_a_part_that_fits() {
        // 0.214 mm wide and 3 m long without spacing: jagua keeps the
        // deflated rectangle, about 0.12 mm wide, and a 0.003 mm part fits.
        let mut source = single(rectangle(0.0, 0.0, 0.003, 1.0), false, 0.214, 3000.0);
        source.parts[0].rotations = Rotations::List { degrees: vec![0.0] };
        source.clearance = 0.0;
        source.edge_clearance = 0.0;
        let prepared = PreparedJob::new(&source).unwrap();
        assert_eq!(prepared.containers[0].len(), 1);
        prepared.ensure_parts_fit(Options::default()).unwrap();
        assert!(prepared.construct(Options::default()).unwrap().complete);
    }

    #[test]
    fn a_sliver_takes_no_parts_whatever_the_spacing() {
        // With equal part and edge spacing the walls do not move, but a 3 m
        // offcut narrower than about the separation is still a sliver.
        for width in [0.05, 0.1, 0.55, 1.0, 1.2] {
            let mut source = single(rectangle(0.0, 0.0, 20.0, 20.0), false, 100.0, 100.0);
            source.clearance = 0.5;
            source.edge_clearance = 0.5;
            let mut offcut = source.stocks[0].clone();
            offcut.id = "offcut".into();
            (offcut.width, offcut.height) = (width, 3000.0);
            source.stocks.insert(0, offcut);
            let prepared = PreparedJob::new(&source).unwrap();
            prepared.ensure_parts_fit(Options::default()).unwrap();
            let construction = prepared.construct(Options::default()).unwrap();
            assert!(construction.complete, "offcut width {width}");
        }
    }

    #[test]
    fn scanned_angles_are_the_middle_steps_of_their_runs() {
        // The issue's strip fits four runs of 0.1-degree steps; their lengths
        // change with the sheet's height, so both parities are checked.
        let mut parities = [false; 2];
        for height in [298.0, 299.0, 300.0, 301.0, 302.0] {
            let source = single(rectangle(0.0, 0.0, 1020.0, 10.0), false, 1000.0, height);
            let prepared = PreparedJob::new(&source).unwrap();
            let mut buffer = prepared.items[0].shape_cd().as_ref().clone();
            let mut fits =
                |step: i64| prepared.fits(0, step.rem_euclid(3600) as f64 / 10.0, &mut buffer);
            let angles = scanned(&prepared);
            assert_eq!(angles.len(), 4, "height {height}");
            for angle in angles {
                let step = (angle * 10.0).round();
                assert_eq!(angle, step / 10.0, "a whole scan step, height {height}");
                let step = step as i64;
                assert!(fits(step));
                let before = (1..).take_while(|&k| fits(step - k)).count();
                let after = (1..).take_while(|&k| fits(step + k)).count();
                // The run's first step plus half its length, rounded down.
                assert_eq!(before, (before + after) / 2, "{angle} at height {height}");
                parities[(before + after + 1) % 2] = true;
            }
        }
        assert_eq!(parities, [true, true]);
    }

    #[test]
    fn mirroring_adds_the_reflected_fitting_angles() {
        // Reflection comes before rotation, so a mirrored part fits at minus
        // the angles at which it fits unmirrored. A long right triangle fits
        // between quarter turns over runs that are not symmetric about them, so
        // only both mirrorings together give angles symmetric about 0 degrees.
        let triangle = Polygon {
            outer: vec![[0.0, 0.0], [1020.0, 0.0], [0.0, 40.0]],
            holes: vec![],
        };
        for allow_mirror in [false, true] {
            let source = single(triangle.clone(), allow_mirror, 1000.0, 300.0);
            let angles = scanned(&PreparedJob::new(&source).unwrap());
            assert_eq!(angles.len(), 4);
            // Mirrored runs' middles round toward their first steps.
            let symmetric = angles.iter().all(|a| {
                angles
                    .iter()
                    .any(|b| ((a + b + 180.0).rem_euclid(360.0) - 180.0).abs() <= 0.1 + 1e-9)
            });
            assert_eq!(symmetric, allow_mirror, "{angles:?}");
        }
    }

    #[test]
    fn angles_found_between_steps_are_the_middles_of_their_ranges() {
        // The issue's strip without spacing, 0.03 mm larger each way than its
        // bounding box and the engine separation at 3600/251 degrees: it fits
        // about 0.004 degrees there, between the scan's steps, and at the three
        // mirrored or opposite angles.
        let angle = (3600.0_f64 / 251.0).to_radians();
        let (width, height) = (
            1020.0 * angle.cos() + 10.0 * angle.sin(),
            1020.0 * angle.sin() + 10.0 * angle.cos(),
        );
        let strip = |room: f64| {
            let mut source = single(
                rectangle(0.0, 0.0, 1020.0, 10.0),
                false,
                width + room,
                height + room,
            );
            source.clearance = 0.0;
            source
        };
        // Items grow and the sheet shrinks by half the separation on each side.
        let source = strip(0.03 + 2.0 * engine_separation(&strip(0.03), 0.0));
        let prepared = PreparedJob::new(&source).unwrap();
        let mut buffer = prepared.items[0].shape_cd().as_ref().clone();
        let angles = scanned(&prepared);
        assert_eq!(angles.len(), 4);
        let fine = 0.0001;
        for angle in angles {
            let mut fits = |k: i32| prepared.fits(0, angle + f64::from(k) * fine, &mut buffer);
            assert!(fits(0));
            let before = (1..).take_while(|&k| fits(-k)).count();
            let after = (1..).take_while(|&k| fits(k)).count();
            assert!(
                before + after > 30,
                "{angle}: {before} + {after} steps of {fine}"
            );
            assert!(before.abs_diff(after) <= 2, "{angle}: {before} and {after}");
        }
    }
}
