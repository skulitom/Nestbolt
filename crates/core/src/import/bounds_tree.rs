//! A tree of bounding boxes, to find the boxes holding a point without testing
//! every box.
use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;

use crate::curves::Point;

/// One box to index.
pub(super) struct Entry {
    /// What lookups return for this box.
    pub index: usize,
    /// `[x0, y0, x1, y1]` in mm.
    pub bounds: [f64; 4],
    /// A value lookups can require to exceed and order by, such as an area.
    pub key: f64,
}

/// Boxes split recursively at a median: of their centres along x or y, or of
/// their keys, whichever leaves a lookup the fewest nodes to visit. Each box
/// is stored once; lookups only visit nodes whose bounds hold the point and
/// whose keys can exceed the bound.
pub(super) struct BoundsTree {
    nodes: Vec<Node>,
    /// Boxes in leaf order, each leaf by key then index.
    boxes: Vec<Leaf>,
}

#[derive(Clone, Copy)]
struct Leaf {
    index: usize,
    bounds: [f64; 4],
    key: f64,
}

struct Node {
    /// Union of the boxes below.
    bounds: [f64; 4],
    /// The smallest and largest keys below.
    min_key: f64,
    max_key: f64,
    /// The node's boxes, `boxes[start..end]`.
    start: usize,
    end: usize,
    /// Child nodes, None for a leaf.
    children: Option<[usize; 2]>,
}

/// The most boxes in a leaf.
const LEAF_SIZE: usize = 8;

fn holds(b: &[f64; 4], p: Point) -> bool {
    b[0] <= p[0] && p[0] <= b[2] && b[1] <= p[1] && p[1] <= b[3]
}

/// How a split orders the boxes.
#[derive(Clone, Copy)]
enum Axis {
    /// By the centre along x (0) or y (1).
    Centre(usize),
    Key,
}

impl Axis {
    fn value(self, leaf: &Leaf) -> f64 {
        match self {
            // Twice the centre, which orders the same.
            Self::Centre(axis) => leaf.bounds[axis] + leaf.bounds[axis + 2],
            Self::Key => leaf.key,
        }
    }
}

impl BoundsTree {
    /// A tree over `entries`. Boxes with non-finite or inverted bounds are
    /// left out.
    pub fn new(entries: &[Entry]) -> Self {
        let valid = |b: &[f64; 4]| b.iter().all(|v| v.is_finite()) && b[0] <= b[2] && b[1] <= b[3];
        let mut boxes: Vec<Leaf> = entries
            .iter()
            .filter(|e| valid(&e.bounds))
            .map(|e| Leaf {
                index: e.index,
                bounds: e.bounds,
                key: e.key,
            })
            .collect();
        let mut nodes = vec![];
        if !boxes.is_empty() {
            let count = boxes.len();
            split(&mut boxes, 0, count, &mut nodes);
        }
        Self { nodes, boxes }
    }

    /// Among the boxes holding `p` whose key exceeds `above`, the one that
    /// `accept` accepts with the smallest key, then index. Nodes are opened by
    /// their smallest key and each leaf's boxes offered in order, so boxes are
    /// offered by increasing key except within a leaf; a box or node that could
    /// not come before the best accepted so far is skipped.
    pub fn first_holding(
        &self,
        p: Point,
        above: f64,
        mut accept: impl FnMut(usize) -> bool,
    ) -> Option<usize> {
        let mut best: Option<Best> = None;
        let mut queue = BinaryHeap::new();
        if !self.nodes.is_empty() {
            queue.push(Reverse(Open {
                key: self.nodes[0].min_key,
                at: 0,
            }));
        }
        while let Some(Reverse(Open { at, .. })) = queue.pop() {
            let node = &self.nodes[at];
            // A node whose smallest key ties the best may hold a lower index.
            if best.is_some_and(|b| node.min_key > b.key) {
                break;
            }
            if node.max_key <= above || !holds(&node.bounds, p) {
                continue;
            }
            if let Some(children) = node.children {
                queue.extend(children.map(|c| {
                    Reverse(Open {
                        key: self.nodes[c].min_key,
                        at: c,
                    })
                }));
                continue;
            }
            for leaf in &self.boxes[node.start..node.end] {
                if leaf.key <= above || !holds(&leaf.bounds, p) {
                    continue;
                }
                let candidate = Best {
                    key: leaf.key,
                    index: leaf.index,
                };
                if best.is_some_and(|b| candidate.order(&b) != Ordering::Less) {
                    break;
                }
                if accept(candidate.index) {
                    best = Some(candidate);
                    break;
                }
            }
        }
        best.map(|b| b.index)
    }
}

/// A box offered by a lookup.
#[derive(Clone, Copy)]
struct Best {
    key: f64,
    index: usize,
}

impl Best {
    /// By key, then index.
    fn order(&self, other: &Self) -> Ordering {
        self.key
            .total_cmp(&other.key)
            .then(self.index.cmp(&other.index))
    }
}

/// A node waiting to be opened, by its smallest key.
struct Open {
    key: f64,
    at: usize,
}

impl Ord for Open {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key.total_cmp(&other.key).then(self.at.cmp(&other.at))
    }
}

impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Open {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Open {}

/// Area of a box, with a floor so that degenerate boxes still compare.
fn area(b: &[f64; 4]) -> f64 {
    let floor = 1e-12 * b.iter().fold(1.0_f64, |m, v| m.max(v.abs()));
    (b[2] - b[0] + floor) * (b[3] - b[1] + floor)
}

/// The bounds of some boxes, and the range of their keys.
struct Extent {
    bounds: [f64; 4],
    min_key: f64,
    max_key: f64,
}

fn extent(part: &[Leaf]) -> Extent {
    part.iter().fold(
        Extent {
            bounds: [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            min_key: f64::INFINITY,
            max_key: f64::NEG_INFINITY,
        },
        |e, leaf| {
            let (b, l) = (e.bounds, &leaf.bounds);
            Extent {
                bounds: [
                    b[0].min(l[0]),
                    b[1].min(l[1]),
                    b[2].max(l[2]),
                    b[3].max(l[3]),
                ],
                min_key: e.min_key.min(leaf.key),
                max_key: e.max_key.max(leaf.key),
            }
        },
    )
}

/// Expected number of a node's two halves a lookup visits, for `part` split
/// at `middle`: a half is visited when its bounds hold the point (in
/// proportion to its area within the node's) and its largest key exceeds the
/// bound (in proportion to the node's keys below it, for a bound drawn from
/// those keys). `sorted_keys` are the node's keys, ascending.
fn split_cost(part: &[Leaf], middle: usize, node_area: f64, sorted_keys: &[f64]) -> f64 {
    [&part[..middle], &part[middle..]]
        .iter()
        .map(|half| {
            let e = extent(half);
            let below = sorted_keys.partition_point(|&k| k < e.max_key).max(1);
            area(&e.bounds) / node_area * below as f64 / sorted_keys.len() as f64
        })
        .sum()
}

/// Build the node for `boxes[start..end]` and those below it, returning its
/// position in `nodes`.
fn split(boxes: &mut [Leaf], start: usize, end: usize, nodes: &mut Vec<Node>) -> usize {
    let part = &mut boxes[start..end];
    let e = extent(part);
    let at = nodes.len();
    nodes.push(Node {
        bounds: e.bounds,
        min_key: e.min_key,
        max_key: e.max_key,
        start,
        end,
        children: None,
    });
    if part.len() <= LEAF_SIZE {
        part.sort_unstable_by(|a, b| a.key.total_cmp(&b.key).then(a.index.cmp(&b.index)));
        return at;
    }
    let middle = part.len() / 2;
    let order = |axis: Axis, part: &mut [Leaf]| {
        part.select_nth_unstable_by(middle, |a, b| axis.value(a).total_cmp(&axis.value(b)));
    };
    let mut sorted_keys: Vec<f64> = part.iter().map(|leaf| leaf.key).collect();
    sorted_keys.sort_unstable_by(f64::total_cmp);
    let node_area = area(&e.bounds);
    let mut best: Option<(f64, Axis)> = None;
    for axis in [Axis::Centre(0), Axis::Centre(1), Axis::Key] {
        let (low, high) = part
            .iter()
            .map(|leaf| axis.value(leaf))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| {
                (l.min(v), h.max(v))
            });
        if low >= high {
            continue;
        }
        order(axis, part);
        let cost = split_cost(part, middle, node_area, &sorted_keys);
        if best.is_none_or(|(c, _)| cost < c) {
            best = Some((cost, axis));
        }
    }
    // Boxes alike on every axis keep any order.
    if let Some((_, axis)) = best {
        order(axis, part);
    }
    let low = split(boxes, start, start + middle, nodes);
    let high = split(boxes, start + middle, end, nodes);
    nodes[at].children = Some([low, high]);
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Entries for `boxes`, each keyed by its index.
    fn entries(boxes: &[[f64; 4]]) -> Vec<Entry> {
        boxes
            .iter()
            .enumerate()
            .map(|(index, bounds)| Entry {
                index,
                bounds: *bounds,
                key: index as f64,
            })
            .collect()
    }

    fn sorted(mut indices: Vec<usize>) -> Vec<usize> {
        indices.sort_unstable();
        indices
    }

    /// Checks `first_holding` against every entry, at no bound and at the mean
    /// key.
    fn assert_finds_every_holder(entries: &[Entry], probes: impl Iterator<Item = Point>) {
        let tree = BoundsTree::new(entries);
        let mean = entries.iter().map(|e| e.key).sum::<f64>() / entries.len() as f64;
        for p in probes {
            for above in [f64::NEG_INFINITY, mean] {
                let mut expected: Vec<&Entry> = entries
                    .iter()
                    .filter(|e| e.key > above && holds(&e.bounds, p))
                    .collect();
                let ids = sorted(expected.iter().map(|e| e.index).collect());
                // With nothing accepted, every holder is offered once, and
                // nothing else.
                expected.sort_by(|a, b| a.key.total_cmp(&b.key).then(a.index.cmp(&b.index)));
                let order: Vec<usize> = expected.iter().map(|e| e.index).collect();
                let mut offered = vec![];
                let none = tree.first_holding(p, above, |i| {
                    offered.push(i);
                    false
                });
                assert_eq!(none, None);
                assert_eq!(sorted(offered), ids, "{p:?} above {above}");
                // The accepted box with the smallest key, then index.
                for wanted in [order.first(), order.get(1), order.last()]
                    .into_iter()
                    .flatten()
                {
                    let accepted = |i: usize| i % 2 == wanted % 2 && order.contains(&i);
                    let first = order.iter().copied().find(|&i| accepted(i));
                    assert_eq!(tree.first_holding(p, above, accepted), first, "{p:?}");
                }
            }
        }
    }

    #[test]
    fn every_box_holding_a_point_is_listed_and_offered_in_key_order() {
        // A 5 x 5 array, a frame around it, a box over a few, a degenerate
        // box and a far outlier, keyed by index, then with equal keys.
        let mut boxes: Vec<[f64; 4]> = (0..25)
            .map(|k| {
                let (x, y) = (f64::from(k % 5) * 13.0, f64::from(k / 5) * 13.0);
                [x - 0.1, y - 0.1, x + 10.1, y + 10.1]
            })
            .collect();
        boxes.extend([
            [-1.0, -1.0, 63.0, 63.0],
            [30.0, 30.0, 30.0, 30.0],
            [12.0, 5.0, 40.0, 33.0],
            [1e5, 1e5, 1e5 + 1.0, 1e5 + 1.0],
        ]);
        let probes = || {
            (0..=65)
                .flat_map(|i| (0..=65).map(move |j| [f64::from(i) - 1.5, f64::from(j) - 1.5]))
                .chain([
                    [62.1, 62.1],
                    [30.0, 30.0],
                    [1e5 + 0.5, 1e5],
                    [-1e9, 1e9],
                    [f64::NAN, 0.0],
                ])
        };
        assert_finds_every_holder(&entries(&boxes), probes());
        let equal: Vec<Entry> = entries(&boxes)
            .into_iter()
            .map(|e| Entry {
                key: (e.index % 3) as f64,
                ..e
            })
            .collect();
        assert_finds_every_holder(&equal, probes());
    }

    #[test]
    fn overlapping_boxes_are_stored_once() {
        // Bounds of long diagonal parts: each box spans most of the drawing.
        let boxes: Vec<[f64; 4]> = (0..2000)
            .map(|k| {
                let shift = f64::from(k) * 0.01;
                [shift, 0.0, 100.0 + shift, 100.0]
            })
            .collect();
        let tree = BoundsTree::new(&entries(&boxes));
        assert_eq!(tree.boxes.len(), boxes.len());
        assert!(tree.nodes.len() < boxes.len());
        let probes = (0..=10).map(|k| [f64::from(k) * 12.0, f64::from(k) * 10.0]);
        assert_finds_every_holder(&entries(&boxes), probes);
    }

    /// Nodes whose bounds a lookup offering every box tests.
    fn visited(tree: &BoundsTree, p: Point, above: f64) -> usize {
        let mut count = 0;
        let mut stack = vec![0];
        while let Some(i) = stack.pop() {
            count += 1;
            let node = &tree.nodes[i];
            if node.max_key > above && holds(&node.bounds, p) {
                stack.extend(node.children.into_iter().flatten());
            }
        }
        count
    }

    #[test]
    fn staggered_strips_split_into_separate_rows() {
        // Strips 1 m long and 0.01 mm thick, in rows 0.5 mm apart, their ends
        // staggered by up to half a metre: the centres spread about as much
        // along x as along y, but only splitting by row separates them.
        let boxes: Vec<[f64; 4]> = (0..2048)
            .map(|k| {
                let (x, y) = (f64::from(k * 7919 % 1000) * 0.5, f64::from(k) * 0.5);
                [x, y, x + 1000.0, y + 0.01]
            })
            .collect();
        let unkeyed: Vec<Entry> = entries(&boxes)
            .into_iter()
            .map(|e| Entry { key: 0.0, ..e })
            .collect();
        let tree = BoundsTree::new(&unkeyed);
        let worst = (0..2047)
            .map(|k| visited(&tree, [700.0, f64::from(k) * 0.5 + 0.25], f64::NEG_INFINITY))
            .max()
            .unwrap();
        assert!(worst < 60, "{worst}");
    }

    #[test]
    fn nested_boxes_offer_the_next_larger_first() {
        // Concentric squares keyed by area: each lookup reaches the next
        // larger square first, whatever the nesting depth.
        let keyed: Vec<Entry> = (1..=4000)
            .map(|k| {
                let r = f64::from(k);
                Entry {
                    index: k as usize - 1,
                    bounds: [-r, -r, r, r],
                    key: 4.0 * r * r,
                }
            })
            .collect();
        let tree = BoundsTree::new(&keyed);
        for i in [0, 1000, 3998] {
            let mut offered = 0;
            let first = tree.first_holding([0.0, 0.0], keyed[i].key, |_| {
                offered += 1;
                true
            });
            assert_eq!((first, offered), (Some(i + 1), 1));
        }
        assert!(visited(&tree, [0.0, 0.0], keyed[3998].key) < 40);
    }

    #[test]
    fn trees_without_boxes_or_with_unusable_ones_hold_nothing() {
        let empty = BoundsTree::new(&[]);
        assert_eq!(
            empty.first_holding([0.0, 0.0], f64::NEG_INFINITY, |_| true),
            None
        );
        let unusable = entries(&[[f64::NAN, 0.0, 1.0, 1.0], [2.0, 2.0, 1.0, 1.0]]);
        let tree = BoundsTree::new(&unusable);
        assert_eq!(
            tree.first_holding([0.5, 0.5], f64::NEG_INFINITY, |_| true),
            None
        );
    }
}
