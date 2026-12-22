//! Compensated common lines between straight outer edges of placed parts.
//!
//! Detection uses analytic line offsets. It does not offset with Clipper (the
//! independent tests do), share holes or share sheet edges. CUT contours stay
//! closed unless the drawn lines are tool paths (`Options::tool_paths`).
use std::collections::HashMap;

use anyhow::{Context, Result, ensure};
use nestbolt_validator::job::{Job, Layout, validate};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::curves::{Contour, Point, Segment, contains, signed_area};
use crate::export::{CutPath, CutPaths, Outline, placed};

mod chains;
mod interlock;
pub(crate) mod length;
pub(crate) mod search;

pub const COLLINEAR_MM: f64 = 0.01;
pub const MIN_SHARED_MM: f64 = 10.0;
const EPS: f64 = 1e-8;
/// How far `inside_point` steps in from a contour's edge: the detection
/// tolerance, beyond the small overlaps that the validator accepts between
/// touching parts.
const INSIDE_MM: f64 = COLLINEAR_MM;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Options {
    /// Physical kerf, at least 0.05 mm. Required unless `tool_paths` is set;
    /// with it, leave it out or set it to 0.
    #[serde(default)]
    #[schemars(transform = without_default)]
    pub kerf_mm: f64,
    /// Spend the last tenth of the search aligning shared cuts. Off by default.
    #[serde(default)]
    pub search_bonus: bool,
    /// Permit placement inside holes at the requested clearance in this common-line job; without
    /// common lines, mode `all` places parts in holes anyway. Only outer edges can share cuts.
    #[serde(default, skip_serializing_if = "crate::project::is_false")]
    pub allow_part_in_hole: bool,
    /// The drawn lines are already the tool paths, with the kerf built in.
    /// Parts may touch, a shared edge is cut once on the drawn line, and CUT
    /// keeps only the rest of each outline, so the export can be cut as is.
    #[serde(default, skip_serializing_if = "crate::project::is_false")]
    pub tool_paths: bool,
}

/// Leaves a serde default out of the schema, where a schema-driven client
/// would fill it in although it is valid only with some other settings.
fn without_default(schema: &mut schemars::Schema) {
    schema.remove("default");
}

impl Options {
    /// Placement noise that shared-edge lengths and gaps tolerate. Tool paths
    /// touch, and noise must not leave an exactly-10 mm contact unshared or a
    /// sliver between two shared stretches, since either would be cut again.
    pub(crate) fn noise_mm(self) -> f64 {
        if self.tool_paths { COLLINEAR_MM } else { EPS }
    }

    pub fn validate(self) -> Result<()> {
        if self.tool_paths {
            ensure!(
                self.kerf_mm == 0.0,
                "tool-path common lines are cut on the drawn lines, which already include the kerf; leave kerf_mm out or set it to 0"
            );
            return Ok(());
        }
        ensure!(
            self.kerf_mm.is_finite() && self.kerf_mm >= 0.05,
            "common-line cutting requires a finite kerf of at least 0.05 mm, or tool_paths for drawn lines that already include it"
        );
        Ok(())
    }
}

/// Arc-length coverage on one original outer contour, for reporting and for
/// excluding future lead attachment points. Intervals may wrap around length.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Coverage {
    pub part_copy: String,
    pub from_mm: f64,
    pub to_mm: f64,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SharedEdge {
    pub from_mm: Point,
    pub to_mm: Point,
    pub owners: [Coverage; 2],
    /// Distance to the other edge's half-kerf offset, bounded by COLLINEAR_MM.
    pub maximum_offset_difference_mm: f64,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Report {
    pub sheet_id: String,
    pub kerf_mm: f64,
    pub collinearity_tolerance_mm: f64,
    /// Shortest shared edge; with tool paths, minus up to 0.01 mm of
    /// placement noise.
    pub minimum_shared_length_mm: f64,
    pub shared_edges: Vec<SharedEdge>,
    pub paths: Vec<Contour>,
    pub shared_length_mm: f64,
    pub cut_length_without_common_mm: f64,
    pub cut_length_with_common_mm: f64,
    pub saved_length_mm: f64,
    pub saved_fraction: f64,
    pub contours_without_common: usize,
    /// Unshared source path pieces plus COMMON paths. Without tool paths,
    /// closed CUT reference contours remain in the export and are not an
    /// extra cutting pass; with them, CUT holds exactly these pieces.
    pub paths_with_common: usize,
    #[serde(skip)]
    pub(crate) parts_in_holes: u32,
    /// With tool paths: each placed copy's cuts in world mm, keyed by
    /// `part_id#copy_index`. The outer contour comes first: closed when it
    /// shares nothing, otherwise as open paths without its shared stretches.
    /// The holes follow, closed.
    #[serde(skip)]
    pub cuts: Option<CutPaths>,
}

#[derive(Clone)]
struct Edge {
    owner: usize,
    a: Point,
    b: Point,
    u: Point,
    normal: Point,
    length: f64,
    from: f64,
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}
fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1]]
}
fn mul(a: Point, s: f64) -> Point {
    [a[0] * s, a[1] * s]
}
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: Point, b: Point) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn distance(a: Point, b: Point) -> f64 {
    let p = sub(a, b);
    p[0].hypot(p[1])
}

fn edges(contour: &Contour, owner: usize, half_kerf: f64) -> Result<(Vec<Edge>, f64)> {
    let polygon = contour.flatten(0.0005)?;
    let area = signed_area(&polygon);
    ensure!(
        area.is_finite() && area.abs() > EPS,
        "common-line outline must enclose a nonzero area"
    );
    ensure!(
        distance(contour.start, contour.end()) < EPS,
        "common-line outlines must be closed"
    );
    let mut result: Vec<Edge> = vec![];
    let mut from = 0.0;
    let mut current = contour.start;
    for segment in &contour.segments {
        let len = length::segment(current, segment);
        ensure!(len.is_finite(), "non-finite common-line contour length");
        let end = segment.end();
        if matches!(segment, Segment::Line { .. }) && len > EPS {
            let u = mul(sub(end, current), 1.0 / len);
            let n = mul([u[1], -u[0]], area.signum());
            let edge = Edge {
                owner,
                a: add(current, mul(n, half_kerf)),
                b: add(end, mul(n, half_kerf)),
                u,
                normal: n,
                length: len,
                from,
            };
            if let Some(last) = result.last_mut()
                && distance(last.b, edge.a) < EPS
                && cross(last.u, edge.u).abs() < 1e-12
                && dot(last.u, edge.u) > 0.0
                && (last.from + last.length - from).abs() < EPS
            {
                last.b = edge.b;
                last.length += len;
            } else {
                result.push(edge);
            }
        }
        current = end;
        from += len;
    }
    // Collinear subdivisions straddling the arbitrary contour start are one
    // edge too. Its coverage continues beyond the perimeter and is wrapped later.
    if result.len() > 1 {
        let first = &result[0];
        let last = result.last().unwrap();
        if first.from < EPS
            && (last.from + last.length - from).abs() < EPS
            && distance(last.b, first.a) < EPS
            && cross(last.u, first.u).abs() < 1e-12
            && dot(last.u, first.u) > 0.0
        {
            let mut last = result.pop().unwrap();
            let first = result.remove(0);
            last.b = first.b;
            last.length += first.length;
            result.push(last);
        }
    }
    Ok((result, from))
}

/// A point just inside a closed contour, beside the middle of its longest
/// flattened edge. Unlike the contour's start, it cannot lie on the wall of a
/// hole that the contour touches.
fn inside_point(contour: &Contour) -> Result<Point> {
    let ring = contour.flatten(0.0005)?;
    let area = signed_area(&ring);
    let (a, b) = ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .max_by(|p, q| distance(*p.0, *p.1).total_cmp(&distance(*q.0, *q.1)))
        .context("contour has no edges")?;
    let u = mul(sub(*b, *a), 1.0 / distance(*a, *b));
    let inward = mul([-u[1], u[0]], area.signum());
    Ok(add(mul(add(*a, *b), 0.5), mul(inward, INSIDE_MM)))
}

fn match_edges(a: &Edge, b: &Edge, owners: &[String], length_slack_mm: f64) -> Option<SharedEdge> {
    if a.owner == b.owner || dot(a.normal, b.normal) > -0.999999 {
        return None;
    }
    let b0 = dot(sub(b.a, a.a), a.u);
    let b1 = dot(sub(b.b, a.a), a.u);
    let lo = 0.0_f64.max(b0.min(b1));
    let hi = a.length.min(b0.max(b1));
    if hi - lo + length_slack_mm < MIN_SHARED_MM {
        return None;
    }
    let from = add(a.a, mul(a.u, lo));
    let to = add(a.a, mul(a.u, hi));
    // Both ends of the actual overlap must be collinear, not only one endpoint
    // of a long tilted edge. The emitted line is exactly A's analytic offset.
    let error = cross(sub(from, b.a), b.u)
        .abs()
        .max(cross(sub(to, b.a), b.u).abs());
    if error > COLLINEAR_MM + EPS {
        return None;
    }
    let t0 = dot(sub(from, b.a), b.u).clamp(0.0, b.length);
    let t1 = dot(sub(to, b.a), b.u).clamp(0.0, b.length);
    Some(SharedEdge {
        from_mm: from,
        to_mm: to,
        maximum_offset_difference_mm: error,
        owners: [
            Coverage {
                part_copy: owners[a.owner].clone(),
                from_mm: a.from + lo,
                to_mm: a.from + hi,
            },
            Coverage {
                part_copy: owners[b.owner].clone(),
                from_mm: b.from + t0.min(t1),
                to_mm: b.from + t0.max(t1),
            },
        ],
    })
}

/// Arc-length intervals of one uncut piece of a closed contour, in cutting
/// order: a piece that runs through the contour's start has two.
type Piece = Vec<[f64; 2]>;

/// Sorted, disjoint arc-length intervals within `0..=length` that `spans`
/// cover on a closed contour of that length. A span past the end wraps.
/// Intervals at most `gap` apart are joined.
fn merged(length: f64, spans: &[&Coverage], gap: f64) -> Vec<[f64; 2]> {
    let mut intervals = vec![];
    for span in spans {
        let width = (span.to_mm - span.from_mm).min(length);
        let start = span.from_mm.rem_euclid(length);
        intervals.push([start, (start + width).min(length)]);
        if start + width > length {
            intervals.push([0.0, start + width - length]);
        }
    }
    intervals.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut merged: Vec<[f64; 2]> = vec![];
    for p in intervals {
        if let Some(last) = merged.last_mut()
            && p[0] <= last[1] + gap
        {
            last[1] = last[1].max(p[1]);
        } else {
            merged.push(p);
        }
    }
    merged
}

/// The pieces of a closed contour of `length` left uncut by the `removed`
/// intervals (from `merged`), in contour order. Pieces no longer than
/// `shortest` are dropped.
fn kept(length: f64, removed: &[[f64; 2]], shortest: f64) -> Vec<Piece> {
    let Some((first, _)) = removed.split_first() else {
        return vec![vec![[0.0, length]]];
    };
    let mut pieces: Vec<Piece> = removed
        .windows(2)
        .map(|pair| vec![[pair[0][1], pair[1][0]]])
        .collect();
    let last = removed[removed.len() - 1];
    pieces.push(
        [[last[1], length], [0.0, first[0]]]
            .into_iter()
            .filter(|i| i[1] - i[0] > EPS)
            .collect(),
    );
    pieces.retain(|piece| piece.iter().map(|i| i[1] - i[0]).sum::<f64>() > shortest);
    pieces
}

/// The stretch of a closed contour between arc lengths `from` and `to`,
/// `0 <= from < to <= length`, as an open path. Stretches end on straight
/// segments, which are split exactly, or within `EPS` of a segment end.
fn stretch(contour: &Contour, lengths: &[f64], from: f64, to: f64) -> Result<Contour> {
    let mut segments = vec![];
    let mut start = None;
    let mut at = 0.0;
    let mut current = contour.start;
    for (segment, &len) in contour.segments.iter().zip(lengths) {
        if at >= to {
            break;
        }
        let (lo, hi) = ((from - at).max(0.0), (to - at).min(len));
        if hi - lo > EPS {
            let t = |x: f64| -> Result<f64> {
                if x <= EPS {
                    return Ok(0.0);
                }
                if x >= len - EPS {
                    return Ok(1.0);
                }
                ensure!(
                    matches!(segment, Segment::Line { .. }),
                    "a shared stretch ends inside a curve"
                );
                Ok(x / len)
            };
            let (t0, t1) = (t(lo)?, t(hi)?);
            let head = if t1 < 1.0 {
                segment.split_at(current, t1)?.0
            } else {
                segment.clone()
            };
            let piece = if t0 > 0.0 {
                head.split_at(current, t0 / t1)?.1
            } else {
                head
            };
            if start.is_none() {
                start = Some(if t0 > 0.0 {
                    segment.split_at(current, t0)?.0.end()
                } else {
                    current
                });
            }
            segments.push(piece);
        }
        at += len;
        current = segment.end();
    }
    Ok(Contour {
        start: start.context("empty contour stretch")?,
        segments,
    })
}

/// A placed copy's cuts with tool paths: the uncut `pieces` of its outer
/// contour (from `kept`) as open paths, then its closed holes. An outer
/// contour without shared stretches stays closed.
fn tool_path_cuts(contours: &[Contour], length: f64, pieces: &[Piece]) -> Result<Vec<CutPath>> {
    let (outer, holes) = contours
        .split_first()
        .context("part has no outer contour")?;
    let closed = |curve: &Contour| CutPath {
        curve: curve.clone(),
        closed: true,
    };
    if let [piece] = pieces
        && piece[..] == [[0.0, length]]
    {
        return Ok(contours.iter().map(closed).collect());
    }
    let mut current = outer.start;
    let lengths: Vec<f64> = outer
        .segments
        .iter()
        .map(|segment| {
            let len = length::segment(current, segment);
            current = segment.end();
            len
        })
        .collect();
    let mut cuts = vec![];
    for piece in pieces {
        let mut curve: Option<Contour> = None;
        for interval in piece {
            let next = stretch(outer, &lengths, interval[0], interval[1])?;
            match &mut curve {
                Some(c) => c.segments.extend(next.segments),
                None => curve = Some(next),
            }
        }
        cuts.push(CutPath {
            curve: curve.context("empty contour piece")?,
            closed: false,
        });
    }
    Ok(cuts.into_iter().chain(holes.iter().map(closed)).collect())
}

/// Validate a layout and derive all compensated shared edges in millimetres.
/// The independent validator still sees the caller's original job and spacing.
pub fn analyze(
    job: &Job,
    layout: &Layout,
    curves: &HashMap<String, Outline>,
    options: Options,
) -> Result<Vec<Report>> {
    options.validate()?;
    ensure!(
        job.parts.iter().all(|p| p.geometry.len() == 1),
        "common-line cutting requires one outer component per part"
    );
    ensure!(
        job.units != nestbolt_validator::Units::Unitless,
        "common-line kerf needs physical mm or inch units"
    );
    ensure!(
        job.clearance * job.units.to_mm() + EPS >= options.kerf_mm,
        "common-line parts must be spaced by at least the kerf; nest again with spacing = kerf"
    );
    let checked = validate(job, layout)?;
    ensure!(
        checked.valid,
        "common-line paths require an independently valid layout: {:?}",
        checked.violations
    );
    let mut reports = vec![];
    for sheet in &layout.sheets {
        let (mut parts, _, _) = placed(job, layout, &sheet.id, curves)?;
        // Stable ownership makes the chosen exact offset independent of layout
        // vector order (the opposing edge may differ by up to 0.01 mm).
        parts.sort_by(|a, b| a.0.cmp(&b.0));
        let owners: Vec<String> = parts.iter().map(|p| p.0.clone()).collect();
        let mut all_edges = vec![];
        let mut lengths = vec![];
        let mut total_length = 0.0;
        let mut contour_count = 0;
        let mut holes = 0;
        let mut inside_hole = vec![false; parts.len()];
        let inside: Vec<Point> = if parts.iter().any(|(_, contours)| contours.len() > 1) {
            parts
                .iter()
                .map(|(_, contours)| inside_point(&contours[0]))
                .collect::<Result<_>>()?
        } else {
            vec![]
        };
        for (owner, (_, contours)) in parts.iter().enumerate() {
            let outer = contours.first().context("part has no outer contour")?;
            let (e, len) = edges(outer, owner, options.kerf_mm / 2.0)?;
            all_edges.extend(e);
            lengths.push(len);
            total_length += len;
            for hole in &contours[1..] {
                let ring = hole.flatten(0.0005)?;
                // Independent validation already checked clearance and ruled out crossings.
                for (i, point) in inside.iter().enumerate() {
                    if i != owner && !inside_hole[i] && contains(&ring, *point) {
                        ensure!(
                            options.allow_part_in_hole,
                            "common-line mode does not allow parts inside holes; nest again with part-in-hole disabled or enable allow_part_in_hole"
                        );
                        inside_hole[i] = true;
                    }
                }
                total_length += length::contour(hole);
                holes += 1;
            }
            contour_count += contours.len();
        }
        // Sweep edge bounds: finger-joint jobs have many short, distant edges.
        // Avoid comparing every one with every other edge in those jobs.
        all_edges.retain(|e| e.length + options.noise_mm() >= MIN_SHARED_MM);
        all_edges.sort_by(|a, b| a.a[0].min(a.b[0]).total_cmp(&b.a[0].min(b.b[0])));
        let mut shared = vec![];
        for (i, a) in all_edges.iter().enumerate() {
            for b in &all_edges[i + 1..] {
                if b.a[0].min(b.b[0]) > a.a[0].max(a.b[0]) + COLLINEAR_MM {
                    break;
                }
                if b.a[1].min(b.b[1]) > a.a[1].max(a.b[1]) + COLLINEAR_MM
                    || b.a[1].max(b.b[1]) < a.a[1].min(a.b[1]) - COLLINEAR_MM
                {
                    continue;
                }
                // Owner order, not the sweep's endpoint order, selects the
                // analytic source line when offsets differ within tolerance.
                let pair = if a.owner < b.owner { (a, b) } else { (b, a) };
                if let Some(edge) = match_edges(pair.0, pair.1, &owners, options.noise_mm()) {
                    shared.push(edge);
                }
            }
        }
        let paths = chains::paths(shared.iter().map(|s| [s.from_mm, s.to_mm]).collect());
        let shared_length = paths.iter().map(length::contour).fold(0.0, |a, b| a + b);
        let mut removed = 0.0;
        let mut unshared_count = holes;
        let mut cuts = options.tool_paths.then(HashMap::new);
        for ((owner, contours), len) in parts.iter().zip(lengths) {
            let spans: Vec<_> = shared
                .iter()
                .flat_map(|s| &s.owners)
                .filter(|s| &s.part_copy == owner)
                .collect();
            let gap = options.noise_mm();
            let pieces = kept(len, &merged(len, &spans, gap), gap);
            removed += len - pieces.iter().flatten().map(|i| i[1] - i[0]).sum::<f64>();
            unshared_count += pieces.len();
            if let Some(cuts) = &mut cuts {
                cuts.insert(owner.clone(), tool_path_cuts(contours, len, &pieces)?);
            }
        }
        let with_common = (total_length - removed + shared_length).max(0.0);
        let saved = total_length - with_common;
        reports.push(Report {
            sheet_id: sheet.id.clone(),
            kerf_mm: options.kerf_mm,
            collinearity_tolerance_mm: COLLINEAR_MM,
            minimum_shared_length_mm: MIN_SHARED_MM,
            shared_edges: shared,
            paths_with_common: unshared_count + paths.len(),
            paths,
            shared_length_mm: shared_length,
            cut_length_without_common_mm: total_length,
            cut_length_with_common_mm: with_common,
            saved_length_mm: saved,
            saved_fraction: if total_length > 0.0 {
                saved / total_length
            } else {
                0.0
            },
            contours_without_common: contour_count,
            parts_in_holes: inside_hole.iter().filter(|&&inside| inside).count() as u32,
            cuts,
        });
    }
    Ok(reports)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f64, y: f64, side: f64) -> Contour {
        Contour {
            start: [x, y],
            segments: [[x + side, y], [x + side, y + side], [x, y + side], [x, y]]
                .into_iter()
                .map(|to| Segment::Line { to })
                .collect(),
        }
    }

    #[test]
    fn tool_path_cuts_join_across_the_start_and_keep_holes_closed() {
        let contours = [square(0.0, 0.0, 10.0), square(4.0, 4.0, 2.0)];
        // Two stretches removed; what is left runs through the contour start.
        let pieces = kept(40.0, &[[3.0, 7.0], [25.0, 35.0]], EPS);
        let cuts = tool_path_cuts(&contours, 40.0, &pieces).unwrap();
        assert_eq!(cuts.len(), 3);
        let [first, second, hole] = &cuts[..] else {
            unreachable!()
        };
        assert!(!first.closed && !second.closed && hole.closed);
        assert_eq!(first.curve.start, [7.0, 0.0]);
        assert_eq!(first.curve.end(), [5.0, 10.0]);
        assert!((first.curve.length() - 18.0).abs() < EPS);
        assert_eq!(second.curve.start, [0.0, 5.0]);
        assert_eq!(second.curve.end(), [3.0, 0.0]);
        assert!((second.curve.length() - 8.0).abs() < EPS);
        assert_eq!(hole.curve.start, [4.0, 4.0]);
    }

    #[test]
    fn tool_path_cuts_keep_untouched_outlines_closed_and_drop_fully_shared_ones() {
        let contours = [square(0.0, 0.0, 10.0)];
        let untouched = tool_path_cuts(&contours, 40.0, &kept(40.0, &[], EPS)).unwrap();
        assert_eq!(untouched.len(), 1);
        assert!(untouched[0].closed);
        let shared = kept(40.0, &[[0.0, 40.0]], EPS);
        assert!(tool_path_cuts(&contours, 40.0, &shared).unwrap().is_empty());
    }

    #[test]
    fn slivers_between_shared_stretches_are_not_cut() {
        let spans = [
            Coverage {
                part_copy: "a".into(),
                from_mm: 10.0,
                to_mm: 20.0,
            },
            Coverage {
                part_copy: "a".into(),
                from_mm: 20.000002,
                to_mm: 39.999995,
            },
        ];
        let spans: Vec<_> = spans.iter().collect();
        let removed = merged(40.0, &spans, COLLINEAR_MM);
        assert_eq!(removed.len(), 1);
        // The 0.000005 mm left before the contour start joins the piece after it.
        let pieces = kept(40.0, &removed, COLLINEAR_MM);
        assert_eq!(pieces, [vec![[39.999995, 40.0], [0.0, 10.0]]]);
        assert!(kept(40.0, &[[0.000004, 39.999995]], COLLINEAR_MM).is_empty());
        // A shared stretch that ends a few ulps short of the contour start
        // leaves no empty interval in the piece that follows it.
        let pieces = kept(40.0, &[[1e-15, 10.0]], COLLINEAR_MM);
        assert_eq!(pieces, [vec![[10.0, 40.0]]]);
    }
}
