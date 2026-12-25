import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { findEdge, fittedCorners, isFaint } from '../src/photo-edge.js';
import type { Pixels } from '../src/photo-edge.js';
import { asSheet, bounds, contains, crossings, distance, doubt, inOrder, measureBy, measureByLength, nearestOn, onMaterial, straightSide, through } from '../src/photo-geometry.js';
import type { Map3, Measure } from '../src/photo-geometry.js';
import { begin, measureWith, offBy, pieceOf, toAsk } from '../src/photo-work.js';
import type { Work } from '../src/photo-work.js';
import type { Point } from '../src/types.js';
import { nest } from './nest.js';
import { openFile, projectIn, saveAsFile } from './projects.js';
import { zipEntry } from './zip-entry.js';

// The outline of a hide or a leftover from a photo. All photos here are made up, so that the true size is known: first
// by the numbers alone, then drawn as pixels, and at last in the app, from the picture to the nested sheet.

const A4: [number, number] = [297, 210];
const LETTER: [number, number] = [279.4, 215.9];
const PICTURE: [number, number] = [4000, 3000];

/** A camera over a table, `far` mm from its middle and `tilt` degrees from straight above: the way from millimetres to pixels. */
function camera({ far = 1200, tilt = 0, side = 0, picture: [w, h] = PICTURE } = {}): Map3 {
  const cross = (a: number[], b: number[]) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  const [t, s] = [tilt * Math.PI / 180, side * Math.PI / 180];
  const forward = [-Math.sin(t) * Math.cos(s), -Math.sin(t) * Math.sin(s), -Math.cos(t)];
  const right = cross(forward, [0, 1, 0]).map((v, _, all) => v / Math.hypot(...all));
  const down = cross(forward, right);
  const lens = 0.6 * Math.hypot(w, h);
  const row = (axis: number[], middle: number) => {
    const v = axis.map((a, i) => lens * a + middle * forward[i]);
    return [v[0], v[1], far * v.reduce((sum, a, i) => sum + a * forward[i], 0)];
  };
  return [...row(right, w / 2), ...row(down, h / 2), forward[0], forward[1], far];
}
const seen = (by: Map3, points: readonly Point[]) => points.map((p) => through(by, p));

/** The corners of a sheet of paper that lies at `at`, turned by `degrees`. */
function sheet([a, b]: readonly [number, number], at: Point = [0, 0], degrees = 0): Point[] {
  const [c, s] = [Math.cos(degrees * Math.PI / 180), Math.sin(degrees * Math.PI / 180)];
  return [[-a, -b], [a, -b], [a, b], [-a, b]].map(([x, y]) => [at[0] + (c * x - s * y) / 2, at[1] + (s * x + c * y) / 2]);
}
const measured = (by: ReturnType<typeof measureBy>): Measure => { if (typeof by === 'string') throw new Error(by); return by; };
/** What the window asks about paper with its corners there, put to within a pixel. */
const asked = (known: Work['known'], corners: Point[], more: Partial<Work> = {}) => {
  const work: Work = { ...begin(known), ...more, marks: corners.map((at) => ({ at, error: 1 })) };
  return toAsk(work, PICTURE, measured(measureWith(work, PICTURE) as Measure));
};
/** How far an outline is off at the least, however it is laid on the real one: half of the largest error between two points. */
const misfit = (got: readonly Point[], real: readonly Point[]) => (
  Math.max(...real.flatMap((p, i) => real.map((q, j) => Math.abs(distance(p, q) - distance(got[i], got[j]))))) / 2);
/** Random numbers that are the same in every run. */
function dice(seed: number) {
  const next = () => { seed = (seed * 1103515245 + 12345) % 2147483648; return seed / 2147483648; };
  return { within: (r: number) => (2 * next() - 1) * r, next };
}

// ---- From four corners to millimetres ----

test('a sheet of paper gives the true size of what lies around it, from above and from the side', () => {
  const [from, to]: Point[] = [[-420, 230], [510, -260]];
  for (const [tilt, side] of [[0, 0], [12, 40], [25, 160], [40, 290]]) for (const turned of [0, 33, 118]) for (const size of [A4, LETTER]) {
    const by = camera({ tilt, side });
    const measure = measured(measureBy([seen(by, sheet(size, [30, -20], turned))], size, PICTURE));
    const [a, b] = onMaterial(measure, seen(by, [from, to]))!;
    expect(distance(a, b)).toBeCloseTo(distance(from, to), 3);
    expect(measure.strain).toBeLessThan(0.005);
    expect(Math.abs(measure.tilt - tilt)).toBeLessThan(2.5);
  }
});

test('the corners can be put in any order', () => {
  const corners = seen(camera({ tilt: 30, side: 200 }), sheet(A4, [0, 0], 20));
  const orders = [0, 1, 2, 3].flatMap((a) => [0, 1, 2, 3].flatMap((b) => [0, 1, 2, 3].filter((c) => new Set([a, b, c]).size === 3).map((c) => [a, b, c, 6 - a - b - c])));
  expect(orders).toHaveLength(24);
  const { toMm, marks } = measured(measureBy([corners], A4, PICTURE));
  for (const order of orders) {
    const points = order.map((i) => corners[i]);
    const measure = measured(measureBy([points], A4, PICTURE));
    expect(measure).toMatchObject({ toMm, marks });
    // Corners that move a little stay the corners they are.
    expect(measure.again(points)).toMatchObject({ toMm, marks });
  }
});

test('corners that no rectangle has are refused, with what is wrong with them', () => {
  // Three on one line, one within the other three, two on one place, and a sheet that is too small to say anything.
  expect(inOrder([[100, 100], [500, 100], [900, 100], [500, 600]])).toBe('line');
  expect(inOrder([[100, 100], [900, 100], [500, 800], [500, 350]])).toBe('between');
  expect(inOrder([[100, 100], [900, 100], [900, 700], [900, 700]])).toBe('small');
  expect(inOrder([[100, 100], [108, 100], [108, 106], [100, 106]])).toBe('small');
  expect(measureBy([[[100, 100], [900, 100], [500, 800], [500, 350]]], A4, PICTURE)).toBe('between');
  expect(measureByLength([10, 10], [12, 11], 300)).toBe('small');
});

test('a photo with several sheets of paper is measured by all of them, whichever way they lie', () => {
  // As far apart as two metres of leather need it, where one sheet alone sees the others badly out of shape.
  const places: [Point, number][] = [[[-880, -210], 12], [[860, 240], 95], [[40, 380], 170]];
  for (const [tilt, side] of [[4, 0], [25, 80], [40, 250]]) for (const count of [2, 3]) {
    const by = camera({ far: 2100, tilt, side });
    const rings = places.slice(0, count).map(([at, turned]) => seen(by, sheet(A4, at, turned)));
    const measure = measured(measureBy(rings, A4, PICTURE));
    expect(measure.off).toBeLessThan(0.01);
    const [a, b] = onMaterial(measure, seen(by, [[-990, -400], [990, 420]]))!;
    expect(distance(a, b)).toBeCloseTo(Math.hypot(1980, 820), 1);
    // A corner that is not the paper's does not go unnoticed.
    const wrong = rings.map((ring, r) => ring.map((p, i): Point => (r === 1 && i === 2 ? [p[0] + 70, p[1] - 50] : p)));
    expect(asked('a4', rings.flat())).toBeNull();
    expect(asked('a4', wrong.flat())).toBe('apart');
  }
});

test('the other paper is noticed by its shape, and so are corners that are not where a sheet has them', () => {
  const lying = (size: readonly [number, number], move: Point = [0, 0]) => (
    seen(camera({ far: 900, tilt: 15, side: 60 }), sheet(size, [20, 10], 8)).map(([x, y], i): Point => (i ? [x, y] : [x + move[0], y + move[1]])));
  expect(asked('a4', lying(LETTER))).toBe('letter');
  expect(asked('letter', lying(A4))).toBe('a4');
  expect(asked('a4', lying(A4))).toBeNull();
  expect(asked('letter', lying(LETTER))).toBeNull();
  // It is asked once: who says that it is A4 is believed, and the corners are what is left to be checked.
  expect(asked('a4', lying(LETTER), { sure: true })).toBe('strange');
  expect(asked('a4', lying(A4, [150, 90]))).toBe('strange');
});

test('where the paper can lie either way round, it is asked', () => {
  // A bed that is almost square: no photo tells its long side from its short one.
  const corners = seen(camera({ far: 1500, tilt: 10, side: 120 }), sheet([608, 600]));
  expect(asked('rectangle', corners, { sides: [608, 600] })).toBe('way');
  expect(asked('rectangle', corners, { sides: [608, 600], sure: true })).toBeNull();
  expect(asked('rectangle', seen(camera({ far: 1500, tilt: 10, side: 120 }), sheet([600, 600])), { sides: [600, 600] })).toBeNull();
  const [one, other] = [false, true].map((exchanged) => measured(measureBy([corners], [608, 600], PICTURE, exchanged)));
  expect([one.size, other.size].map((size) => size![0]).sort()).toEqual([600, 608]);
});

test('what lies beyond the horizon of the photo has no size', () => {
  const by = camera({ tilt: 72, side: 270 });
  const measure = measured(measureBy([seen(by, sheet(A4))], A4, PICTURE));
  expect(onMaterial(measure, seen(by, [[300, 200], [-300, 100]]))).not.toBeNull();
  expect(onMaterial(measure, [[2000, 1500], [2000, 20]])).toBeNull();
});

test('the outline is off by no more than the window says', () => {
  // Corners up to a pixel beside those of the paper, points up to three beside the edge, and a lens that bends.
  const { within, next } = dice(7);
  const hide = Array.from({ length: 40 }, (_, i): Point => {
    const a = i / 40 * 2 * Math.PI;
    return [480 * Math.cos(a) * (1 + 0.1 * Math.cos(3 * a)), 330 * Math.sin(a) * (1 + 0.08 * Math.sin(4 * a))];
  });
  let held = 0;
  for (let photo = 0; photo < 100; photo++) {
    const by = camera({ far: 1000 + within(100), tilt: 5 + 30 * next(), side: 360 * next() });
    const bend = within(0.004);
    const shot = (points: Point[], error: number) => seen(by, points).map(([x, y]): Point => {
      const [u, v] = [x - 2000, y - 1500];
      const k = 1 + bend * (u * u + v * v) / 2500 ** 2;
      return [2000 + k * u + within(error), 1500 + k * v + within(error)];
    });
    const marks = shot(sheet(A4, [within(60), within(60)], within(180)), 1);
    const outline = shot(hide, 3);
    const measure = measured(measureBy([marks], A4, PICTURE));
    const got = onMaterial(measure, outline)!;
    const said = doubt(measure, marks, outline, PICTURE, { marks: [1, 1, 1, 1], points: outline.map(() => 1.5) });
    if (misfit(got, hide) <= said) held++;
    expect(said).toBeLessThan(40);
  }
  expect(held).toBeGreaterThanOrEqual(95);
});

test('who goes on with a corner that is not the paper\'s is told that the outline can be far off', () => {
  const by = camera({ far: 1000, tilt: 20, side: 40 });
  const piece: Point[] = [[-400, -280], [400, -280], [400, 280], [-400, 280]];
  for (const papers of [[sheet(A4)], [sheet(A4, [-250, 0]), sheet(A4, [250, 0], 20)]]) {
    const right = papers.flatMap((ring) => seen(by, ring));
    const wrong = right.map(([x, y], i): Point => (i === 1 ? [x + 90, y + 40] : [x, y]));
    const [good, bad] = [right, wrong].map((corners) => {
      const work: Work = { ...begin('a4'), marks: corners.map((at) => ({ at, error: 1 })), outline: seen(by, piece), closed: true, fuzz: piece.map(() => 1) };
      const measure = measured(measureWith(work, PICTURE) as Measure);
      return { said: offBy(work, measure, PICTURE), off: misfit(onMaterial(measure, work.outline)!, piece) };
    });
    expect(good.off).toBeLessThan(good.said);
    expect(bad.off).toBeGreaterThan(good.said);
    expect(bad.said).toBeGreaterThan(bad.off);
  }
});

test('every point of the edge counts with the care it was put with', () => {
  const by = camera({ far: 700, tilt: 10, side: 40 });
  const piece: Point[] = [[-250, -180], [250, -180], [250, 180], [-250, 180]];
  const work: Work = { ...begin('a4'), marks: seen(by, sheet(A4)).map((at) => ({ at, error: 1 })), outline: seen(by, piece), closed: true };
  const measure = measured(measureWith(work, PICTURE) as Measure);
  const off = (...fuzz: number[]) => offBy({ ...work, fuzz }, measure, PICTURE);
  // One that a finger put from far away is the worst place of all; with care it is as good as the others.
  expect(off(12, 1, 1, 1)).toBeGreaterThan(2 * off(1, 1, 1, 1));
  expect(off(12, 12, 12, 12)).toBeGreaterThanOrEqual(off(12, 1, 1, 1));
});

// ---- The outline ----

test('an outline that crosses, touches or runs back along itself is found where it does', () => {
  const cases: [string, Point[], Point[]][] = [
    ['a plain one', [[0, 0], [10, 0], [10, 10], [0, 10]], []],
    ['points on a straight side', [[0, 0], [5, 0], [10, 0], [10, 10], [0, 10]], []],
    ['a point twice', [[0, 0], [10, 0], [10, 0], [10, 10], [0, 10]], []],
    ['a bow tie', [[0, 0], [10, 10], [10, 0], [0, 10]], [[5, 5]]],
    ['a point on another side', [[0, 0], [10, 0], [10, 10], [5, 0], [0, 10]], [[5, 0]]],
    ['a point on another point', [[0, 0], [5, 5], [10, 0], [10, 10], [5, 5], [0, 10]], [[5, 5]]],
    ['a line there and back', [[0, 0], [10, 0], [16, 0], [10, 0], [10, 10], [0, 10]], [[10, 0], [16, 0]]],
    ['two crossings', [[0, 0], [10, 0], [10, 4], [-2, 4], [-2, 6], [10, 6], [10, 10], [0, 10]], [[0, 4], [0, 6]]],
  ];
  const sorted = (points: Point[]) => points.map((p) => p.map((v) => Math.round(v * 1e6) / 1e6)).sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  for (const [name, ring, where] of cases) expect(sorted(crossings(ring)), name).toEqual(where);
});

test('a sheet starts at the bottom left, and can lie straight to the longest side of the piece', () => {
  // A plate with its long side, 500 mm, 30 degrees from level; a hand put a point on that side that is a little beside it.
  const [c, s] = [Math.cos(Math.PI / 6), Math.sin(Math.PI / 6)];
  const plate: Point[] = [[0, 0], [250, 0.4], [500, 0], [500, 180], [320, 180], [320, 300], [0, 300]];
  const spot: Point[] = [[50, 50], [80, 50], [80, 90], [50, 90]];
  const turned = (ring: Point[]) => ring.map(([x, y]): Point => [70 + c * x - s * y, -40 + s * x + c * y]);
  for (const ring of [turned(plate), turned(plate).reverse()]) {
    const { length, radians } = straightSide(ring);
    expect(length).toBeCloseTo(500, 0);
    const { width_mm, height_mm, outline_mm: [{ outer }], defects_mm } = asSheet(ring, [turned(spot)], { radians });
    expect([width_mm, height_mm].map(Math.round)).toEqual([500, 300]);
    expect(bounds(outer).map(Math.round)).toEqual([0, 0, 500, 300]);
    expect(bounds(defects_mm[0].outer).map(Math.round)).toEqual([50, 50, 80, 90]);
  }
  // It is turned no farther than to the next level or upright place, so that it looks as in the photo.
  expect(straightSide(turned(plate).map(([x, y]): Point => [-y, x])).radians).toBeCloseTo(-Math.PI / 6, 2);
  // On a machine's bed the piece stays where it lies, and the bed is the sheet.
  const onBed = asSheet(turned(plate).map(([x, y]) => [x + 130, y + 60]), [], { bed: [900, 600] });
  expect([onBed.width_mm, onBed.height_mm]).toEqual([900, 600]);
  expect(onBed.outline_mm[0].outer[0]).toEqual([200, 20]);
});

test('what of a piece goes over the border of its bed is cut off, in as many pieces as are left', () => {
  const bed: [number, number] = [100, 60];
  const cases: [string, Point[], Point[][]][] = [
    ['on the bed', [[10, 10], [90, 10], [90, 50], [10, 50]], [[[10, 10], [90, 10], [90, 50], [10, 50]]]],
    ['over a corner', [[-20, -20], [40, -20], [40, 30], [-20, 30]], [[[0, 0], [40, 0], [40, 30], [0, 30]]]],
    ['all around it', [[-20, -20], [140, -20], [140, 90], [-20, 90]], [[[0, 0], [100, 0], [100, 60], [0, 60]]]],
    ['along its border', [[0, 0], [30, 0], [50, 20], [70, 0], [100, 0], [100, 60], [0, 60]], [[[0, 0], [30, 0], [50, 20], [70, 0], [100, 0], [100, 60], [0, 60]]]],
    ['two legs on it', [[10, 10], [30, 10], [30, 80], [60, 80], [60, 20], [80, 20], [80, 100], [10, 100]],
      [[[10, 10], [30, 10], [30, 60], [10, 60]], [[60, 20], [80, 20], [80, 60], [60, 60]]]],
    ['a tip that ends on the border', [[10, 80], [50, 60], [90, 80]], []],
    ['beside it', [[110, 10], [140, 10], [140, 40]], []],
  ];
  /** Rings that begin elsewhere, or go around the other way, are the same. */
  const plain = (rings: Point[][]) => rings.map((ring) => ring.map((p) => p.join(' ')).sort().join(', ')).sort();
  for (const [name, ring, left] of cases) for (const way of [ring, [...ring].reverse(), [...ring.slice(3), ...ring.slice(0, 3)]]) {
    const { width_mm, height_mm, outline_mm } = asSheet(way, [], { bed });
    expect([width_mm, height_mm], name).toEqual(bed);
    expect(plain(outline_mm.map((p) => p.outer)), name).toEqual(plain(left));
    for (const { outer } of outline_mm) expect(crossings(outer), name).toEqual([]);
  }
});

test('a length measured on the real piece sets the size of all of it', () => {
  const by = camera({ tilt: 20, side: 30 });
  const plate: Point[] = [[-300, -200], [300, -200], [300, 100], [-300, 100]];
  const work: Work = { ...begin('a4'), marks: seen(by, sheet(A4, [0, 0])).map((at) => ({ at, error: 0.7 })), outline: seen(by, plate), closed: true, fuzz: plate.map(() => 1),
    spots: [seen(by, [[100, 0], [140, 0], [140, 30]])] };
  const measure = measured(measureWith(work, PICTURE) as Measure);
  const piece = pieceOf(work, measure)!;
  expect(piece.length).toBeCloseTo(Math.hypot(600, 300), 1);
  expect([piece.sheet.width_mm, piece.sheet.height_mm]).toEqual([600, 300]);
  const real: Work = { ...work, real: { ends: piece.ends, mm: 1.02 * piece.length } };
  const larger = pieceOf(real, measure)!.sheet;
  expect(larger.width_mm).toBeCloseTo(612, 1);
  expect(bounds(larger.defects_mm[0].outer)[2]).toBeCloseTo(1.02 * 440, 1);
  // It takes the largest doubt away, and is forgotten when one of its ends moves.
  expect(offBy(real, measure, PICTURE)).toBeLessThan(offBy(work, measure, PICTURE));
  expect(pieceOf({ ...real, outline: real.outline.map(([x, y]) => [x + 1, y]) }, measure)!.sheet.width_mm).toBeCloseTo(600, 0);
});

// ---- The edge in the pixels ----

type Colour = readonly [number, number, number];
/** Shapes painted one over the other, a little uneven as a camera sees them. */
function painted(width: number, height: number, ground: Colour, shapes: readonly (readonly [readonly Point[], Colour])[]): Pixels {
  const { within } = dice(3);
  const data = new Uint8ClampedArray(4 * width * height);
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) {
    const sum = [0, 0, 0];
    for (const [dx, dy] of [[0.25, 0.25], [0.75, 0.25], [0.25, 0.75], [0.75, 0.75]]) {
      const top = shapes.filter(([ring]) => contains(ring, [x + dx, y + dy])).pop();
      (top?.[1] ?? ground).forEach((v, c) => { sum[c] += v / 4; });
    }
    const speck = within(7);
    data.set([...sum.map((v) => v + speck + within(3)), 255], 4 * (y * width + x));
  }
  return { data, width, height };
}
/** How far the farthest point of one ring is from the line of the other. */
const farFrom = (ring: readonly Point[], line: readonly Point[]) => Math.max(...ring.map((p) => Math.min(...line.map((q, i) => distance(p, nearestOn(q, line[(i + 1) % line.length], p))))));

const PLATE: Point[] = [[70, 60], [330, 52], [338, 120], [420, 124], [410, 300], [230, 292], [84, 306]];
const HOLE: Point[] = [[340, 200], [372, 204], [368, 240], [338, 236]];
const PAPER: Point[] = [[150, 130], [262, 124], [268, 204], [155, 211]];
const [FLOOR, BROWN, WHITE]: Colour[] = [[150, 152, 156], [108, 74, 48], [240, 240, 238]];

test('the edge is found by colour, with the hole in the piece and without the paper on it', () => {
  const picture = painted(480, 360, FLOOR, [[PLATE, BROWN], [HOLE, FLOOR], [PAPER, WHITE]]);
  const { outline, spots } = findEdge(picture, { piece: [[120, 260]], other: [], papers: [PAPER] })!;
  expect(Math.max(farFrom(outline, PLATE), farFrom(PLATE, outline))).toBeLessThan(2.5);
  expect(outline.length).toBeLessThan(16);
  expect(spots).toHaveLength(1);
  expect(Math.max(farFrom(spots[0], HOLE), farFrom(HOLE, spots[0]))).toBeLessThan(2.5);
  // The line is on an edge that shows, and one across the piece is not.
  expect(isFaint(picture, PLATE[0], PLATE[1])).toBe(false);
  expect(isFaint(picture, [100, 240], [240, 270])).toBe(true);
});

test('further clicks add what is missing from the piece and take out what is not of it', () => {
  // A hide with a white part, and a brown box that almost touches it.
  const white: Point[] = [[70, 60], [330, 52], [336, 110], [76, 112]];
  const box: Point[] = [[421, 200], [470, 200], [470, 280], [421, 280]];
  const picture = painted(480, 360, FLOOR, [[PLATE, BROWN], [white, WHITE], [box, [120, 60, 40]], [PAPER, WHITE]]);
  const { outline } = findEdge(picture, { piece: [[120, 260], [200, 80]], other: [[440, 240]], papers: [PAPER] })!;
  expect(Math.max(farFrom(outline, PLATE), farFrom(PLATE, outline))).toBeLessThan(3);
});

test('where everything has one colour, no edge is made up', () => {
  const picture = painted(300, 200, FLOOR, []);
  expect(findEdge(picture, { piece: [[150, 100]], other: [], papers: [] })).toBeNull();
});

test('corners near those of the paper are put where its edges meet, and left alone where none are', () => {
  const picture = painted(480, 360, FLOOR, [[PLATE, BROWN], [PAPER, WHITE]]);
  const near = PAPER.map(([x, y], i): Point => [x + [4, -3, 5, -2][i], y + [3, 4, -4, -5][i]]);
  const { corners, exact } = fittedCorners(picture, inOrder(near) as Point[], 10);
  expect(exact).toEqual([true, true, true, true]);
  expect(farFrom(corners, PAPER)).toBeLessThan(0.5);
  for (const corner of PAPER) expect(Math.min(...corners.map((p) => distance(p, corner)))).toBeLessThan(0.6);
  const nowhere: Point[] = [[100, 280], [200, 280], [200, 230], [100, 230]];
  const left = fittedCorners(picture, nowhere, 10);
  expect(left.exact).toEqual([false, false, false, false]);
  expect(left.corners).toEqual(nowhere);
});

// ---- In the app ----

const drawing = (width: number, height: number) => ({ name: 'tag.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(
  `<svg xmlns="http://www.w3.org/2000/svg" width="${width}mm" height="${height}mm" viewBox="0 0 ${width} ${height}"><rect width="${width}" height="${height}" fill="none" stroke="#000"/></svg>`) });

/** The leftover of these photos: 640 × 420 mm with a corner cut off and a hole, and paper near its middle. */
const LEFTOVER: Point[] = [[-320, -210], [320, -210], [320, 60], [180, 210], [-320, 210]];
const BURNT: Point[] = [[200, -120], [250, -120], [250, -70], [200, -70]];
const SMALL: [number, number] = [1600, 1200];
const VIEW = camera({ far: 820, tilt: 14, side: 240, picture: SMALL });

/** A photo of it as a file: straight lines stay straight in one, so that painting its corners is enough. */
async function photo(page: Page, paper: readonly [number, number] = A4, name = 'leftover.jpg') {
  const shapes = [[LEFTOVER, '#6e4a30'], [BURNT, '#97999c'], [sheet(paper, [-60, 0], 6), '#f2f2ee']] as const;
  const url = await page.evaluate(([w, h, shapes]) => {
    const canvas = document.createElement('canvas');
    [canvas.width, canvas.height] = [w, h];
    const context = canvas.getContext('2d')!;
    context.fillStyle = '#97999c';
    context.fillRect(0, 0, w, h);
    for (const [ring, colour] of shapes) {
      context.beginPath();
      for (const [x, y] of ring) context.lineTo(x, y);
      context.fillStyle = colour;
      context.fill();
    }
    return canvas.toDataURL('image/jpeg', 0.95);
  }, [...SMALL, shapes.map(([ring, colour]) => [seen(VIEW, ring), colour] as const)] as const);
  return { name, mimeType: 'image/jpeg', buffer: Buffer.from(url.split(',')[1], 'base64') };
}
const windowOf = (page: Page) => page.getByRole('dialog', { name: 'Outline from a photo' });
const openWindow = (page: Page) => page.getByRole('button', { name: 'Outline from a photo for sheet size 1' }).click();
const choose = (page: Page, file: { name: string; mimeType: string; buffer: Buffer }) => windowOf(page).locator('input[type=file]').setInputFiles(file);
/** Where a place on the table is on the screen: the whole photo is shown, 12 pixels from the edges of its stage. */
async function onScreen(page: Page, p: Point): Promise<Point> {
  const box = (await page.locator('.photo-stage').boundingBox())!;
  const scale = Math.min((box.width - 24) / SMALL[0], (box.height - 24) / SMALL[1]);
  const [x, y] = through(VIEW, p);
  return [box.x + box.width / 2 + scale * (x - SMALL[0] / 2), box.y + box.height / 2 + scale * (y - SMALL[1] / 2)];
}
async function click(page: Page, p: Point, beside = 0) {
  const [x, y] = await onScreen(page, p);
  await page.mouse.click(x + beside, y - beside);
}
const next = (page: Page) => windowOf(page).getByRole('button', { name: /^Next/ });
/** The two numbers of a size on the page, such as "640 × 420 mm". */
const numbers = (text: string) => text.match(/[\d.]+/g)!.slice(0, 2).map(Number);
const near = (got: number[], want: number[], by: number) => got.forEach((v, i) => expect(Math.abs(v - want[i]), `${got} for ${want}`).toBeLessThan(by));

test('a photo of a leftover becomes its sheet in true size, and the parts are nested on it', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(drawing(120, 90));
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await openWindow(page);
  await expect(windowOf(page)).toContainText('The photo stays in your browser.');
  await choose(page, await photo(page));
  // Corners a little beside those of the paper are put on them.
  for (const corner of sheet(A4, [-60, 0], 6)) await click(page, corner, 2);
  await expect(windowOf(page)).toContainText('exactly where the edges of the paper meet');
  await expect(windowOf(page).getByRole('img', { name: 'The photo as seen from straight above' })).toBeVisible();
  await next(page).click();
  await click(page, [-250, -150]);
  await expect(windowOf(page)).toContainText('Bad spot 1', { timeout: 60_000 });
  await next(page).click();
  const size = windowOf(page).locator('.photo-size');
  near(numbers(await size.innerText()), [640, 420], 4);
  await expect(windowOf(page)).toContainText(/up to about \d+(\.\d+)? mm off/);
  await expect(windowOf(page).getByLabel(/^Keep parts .* from the edge and from bad spots$/)).toBeChecked();
  // From A to B it is the longest way across the piece, as the tape says.
  await windowOf(page).getByLabel(/^From A to B it is/).fill(String(Math.round(Math.hypot(640, 420))));
  near(numbers(await size.innerText()), [640, 420], 2);
  await windowOf(page).getByRole('button', { name: 'Use this outline' }).click();
  await expect(windowOf(page)).toHaveCount(0);

  const row = page.locator('fieldset.sheet-row').first();
  near([Number(await row.getByLabel('Width').inputValue()), Number(await row.getByLabel('Height').inputValue())], [640, 420], 2);
  await expect(row.getByLabel('Count')).toHaveValue('1');
  await expect(row.getByLabel('Use sheet size 1 first')).toBeChecked();
  await expect(row.locator('.sheet-about')).toContainText('From leftover.jpg, 1 bad spot');
  await expect(row.getByLabel('Name of sheet size 1')).toHaveValue('leftover');
  await expect(page.locator('.sheet-messages')).toContainText(/Sheet size 1: outline from leftover\.jpg, .* 1 bad spot\. Edge spacing is now/);
  const spacing = Number(await page.getByLabel('Edge spacing').inputValue());
  expect(spacing).toBeGreaterThan(1);

  await page.locator('table.parts tbody tr').getByRole('spinbutton').first().fill('4');
  await page.getByLabel('Time').fill('3');
  await nest(page);
  await expect(page.locator('.summary')).toContainText('4/4');
  // The outline is in both files, to be laid on the real piece.
  await expect(page.locator('.results')).toContainText('the outline of the sheet on SHEET');
  await expect(page.locator('.results')).toContainText('Lay the outline of the sheet over the real piece, and do not cut it.');
  const [svg] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: /^(Sheet 1 )?SVG$/ }).first().click()]);
  expect(readFileSync((await svg.path())!, 'utf8')).toMatch(/<g id="SHEET"[^>]*>\s*<path/);
  const [dxf] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: /^(Sheet 1 )?DXF$/ }).first().click()]);
  expect(readFileSync((await dxf.path())!, 'utf8')).toMatch(/LWPOLYLINE[\s\S]*?\n8\r?\nSHEET\r?\n/);
  const [zip] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Download all sheets (ZIP)' }).click()]);
  expect(zipEntry((await zip.path())!, `sheets/${svg.suggestedFilename()}`)).toContain('id="SHEET"');

  // The project keeps the outline and the bad spot, and nothing of the photo.
  const project = await saveAsFile(page);
  const kept = zipEntry(project, 'project.json');
  const saved = JSON.parse(kept).request.sheets[0];
  near(bounds(saved.outline_mm[0].outer), [0, 0, 640, 420], 2);
  expect(saved.defects_mm).toHaveLength(1);
  expect(kept).not.toMatch(/data:image|image\/jpeg/);
  await openFile(page, project);
  await expect(page.locator('fieldset.sheet-row').first().getByLabel('Count')).toHaveValue('1');
});

test('using an outline is one step, which Undo takes back', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('radio', { name: 'in', exact: true }).check();
  const row = page.locator('fieldset.sheet-row').first();
  const before = [await row.getByLabel('Width').inputValue(), await row.getByLabel('Height').inputValue(), await page.getByLabel('Edge spacing').inputValue()];
  await openWindow(page);
  // In inches the paper is Letter unless it is said otherwise, and all sizes are in inches.
  await choose(page, await photo(page, LETTER));
  await expect(windowOf(page).getByLabel('What in the photo has a size that you know?')).toHaveValue('letter');
  for (const corner of sheet(LETTER, [-60, 0], 6)) await click(page, corner, 2);
  await expect(windowOf(page)).toContainText(/in squares of \d+(\.\d+)? in\./);
  await next(page).click();
  await windowOf(page).getByRole('radio', { name: 'Points' }).check();
  for (const corner of LEFTOVER) await click(page, corner);
  await expect(next(page)).toBeDisabled();
  await windowOf(page).getByRole('button', { name: 'Close the line' }).click();
  // The keys take back what was done in the window, and not in the page behind it.
  await page.keyboard.press('ControlOrMeta+z');
  await expect(next(page)).toBeDisabled();
  await page.keyboard.press('ControlOrMeta+Shift+z');
  await next(page).click();
  near(numbers(await windowOf(page).locator('.photo-size').innerText()), [640 / 25.4, 420 / 25.4], 0.2);
  await expect(windowOf(page)).toContainText(/up to about \d+(\.\d+)? in off/);
  await windowOf(page).getByRole('button', { name: 'Use this outline' }).click();
  near([Number(await row.getByLabel('Width').inputValue())], [640 / 25.4], 0.2);
  await expect(page.locator('.sheet-messages')).toContainText(/outline from leftover\.jpg, 25\.\d+ × 16\.\d+ in/);
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  expect([await row.getByLabel('Width').inputValue(), await row.getByLabel('Height').inputValue(), await page.getByLabel('Edge spacing').inputValue()]).toEqual(before);
  await expect(row.getByLabel('Use sheet size 1 first')).toHaveCount(0);
  await page.getByRole('button', { name: 'Redo', exact: true }).click();
  near([Number(await row.getByLabel('Width').inputValue())], [640 / 25.4], 0.2);
});

test('an outline that crosses itself is ringed where it does, and cannot be used until it is mended', async ({ page }) => {
  await page.goto('/');
  await openWindow(page);
  await choose(page, await photo(page));
  for (const corner of sheet(A4, [-60, 0], 6)) await click(page, corner);
  await next(page).click();
  await windowOf(page).getByRole('radio', { name: 'Points' }).check();
  for (const corner of LEFTOVER) await click(page, corner);
  await click(page, LEFTOVER[0]);
  await expect(next(page)).toBeEnabled();
  const drag = async (from: Point, to: Point) => {
    await page.mouse.move(...await onScreen(page, from));
    await page.mouse.down();
    await page.mouse.move(...await onScreen(page, to), { steps: 6 });
    await page.mouse.up();
  };
  await drag(LEFTOVER[1], [-400, 120]);
  await expect(windowOf(page).getByRole('alert')).toContainText('The line crosses or touches itself');
  expect(await page.locator('.photo-cross').count()).toBeGreaterThan(0);
  await expect(next(page)).toBeDisabled();
  await drag([-400, 120], LEFTOVER[1]);
  await expect(windowOf(page).getByRole('alert')).toHaveCount(0);
  await expect(next(page)).toBeEnabled();

  // To look for the edge now would lose this line, and it says so before.
  await windowOf(page).getByRole('radio', { name: 'Find the edge' }).check();
  await expect(windowOf(page)).toContainText('the points that you put by hand are gone');
  await windowOf(page).getByRole('radio', { name: 'Points' }).check();

  // A click on the line adds a point, and one that was clicked can be taken out.
  const points = page.locator('.photo-line.edge circle');
  await click(page, [0, -210]);
  await expect(points).toHaveCount(6);
  await windowOf(page).getByRole('button', { name: 'Take this point out' }).click();
  await expect(points).toHaveCount(5);
  // A bad spot is drawn the same way.
  await windowOf(page).getByRole('radio', { name: 'Bad spots' }).check();
  for (const corner of [...BURNT, BURNT[0]]) await click(page, corner);
  await expect(windowOf(page)).toContainText(/Bad spot 1, 5\d × 5\d mm|Bad spot 1, 4\d × 4\d mm/);
  // To look for the edge after all keeps it, and what is found at its place is not a second one.
  const drawn = await page.locator('.photo-line.spot path').first().getAttribute('d');
  await windowOf(page).getByRole('radio', { name: 'Find the edge' }).check();
  await click(page, [-250, -150]);
  await expect(windowOf(page)).toContainText('Click what is missing, or what does not belong to the piece.', { timeout: 60_000 });
  expect(await page.locator('.photo-line.spot path').first().getAttribute('d')).toBe(drawn);
  await expect(windowOf(page)).not.toContainText('Bad spot 2');
  // Closing asks first, because nothing of this is kept.
  await page.keyboard.press('Escape');
  await expect(windowOf(page)).toContainText('Close without this outline?');
  await windowOf(page).getByRole('button', { name: 'Go on' }).click();
  await expect(windowOf(page)).toContainText('Bad spot 1');
  await page.keyboard.press('Escape');
  await windowOf(page).getByRole('button', { name: 'Close without it' }).click();
  await expect(windowOf(page)).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeDisabled();
});

test('paper that looks like another one is asked about before anything is measured with it', async ({ page }) => {
  await page.goto('/');
  await openWindow(page);
  await choose(page, await photo(page, LETTER));
  for (const corner of sheet(LETTER, [-60, 0], 6)) await click(page, corner);
  await expect(windowOf(page).getByRole('alert')).toContainText('These corners fit Letter paper better than A4. Which one is it?');
  await expect(next(page)).toBeDisabled();
  await windowOf(page).getByRole('button', { name: 'It is Letter paper' }).click();
  await expect(windowOf(page).getByRole('alert')).toHaveCount(0);
  await expect(windowOf(page).getByLabel('What in the photo has a size that you know?')).toHaveValue('letter');
  await expect(next(page)).toBeEnabled();
});

test('the browser asks before it reloads a page with an outline that is not used yet', async ({ page }) => {
  const asked: string[] = [];
  page.on('dialog', (question) => { asked.push(question.type()); void question.accept(); });
  await page.goto('/');
  await openWindow(page);
  await choose(page, await photo(page));
  await expect(page.locator('.photo-stage')).toBeVisible();
  await page.reload();
  expect(asked).toEqual([]);
  await openWindow(page);
  await choose(page, await photo(page));
  await click(page, [0, 0]);
  await expect(windowOf(page)).toContainText('3 more corners.');
  await page.reload();
  expect(asked).toEqual(['beforeunload']);
});

test('the corners can be put and moved with the keys alone', async ({ page }) => {
  await page.goto('/');
  await openWindow(page);
  await choose(page, await photo(page));
  const stage = page.locator('.photo-stage');
  await stage.focus();
  const box = (await stage.boundingBox())!;
  let at: Point = [box.x + box.width / 2, box.y + box.height / 2];
  for (const corner of sheet(A4, [-60, 0], 6)) {
    const to = await onScreen(page, corner);
    for (const [k, back, on] of [[0, 'ArrowLeft', 'ArrowRight'], [1, 'ArrowUp', 'ArrowDown']] as const) {
      let left = Math.round(to[k] - at[k]);
      at = [k ? at[0] : at[0] + left, k ? at[1] + left : at[1]];
      const key = left < 0 ? back : on;
      left = Math.abs(left);
      for (const [step, held] of [[50, 'Shift+'], [10, ''], [1, 'Alt+']] as const) for (; left >= step; left -= step) await page.keyboard.press(held + key);
    }
    await page.keyboard.press('Enter');
  }
  await expect(windowOf(page)).toContainText('exactly where the edges of the paper meet');
  await expect(windowOf(page).getByRole('alert')).toHaveCount(0);
  await page.keyboard.press('PageDown');
  await expect(stage.locator('[aria-live]')).toHaveText('Corners, point 1 of 4');
  for (let i = 0; i < 6; i++) await page.keyboard.press('Shift+ArrowRight');
  await expect(windowOf(page).getByRole('alert')).toContainText('does not look like this in a photo. Check the corners');
  await page.keyboard.press('ControlOrMeta+z');
  await expect(windowOf(page).getByRole('alert')).toHaveCount(0);
});

test('a corner that was moved with care stays there while others are put where the edges meet', async ({ page }) => {
  await page.goto('/');
  await openWindow(page);
  await choose(page, await photo(page));
  for (const corner of sheet(A4, [-60, 0], 6)) await click(page, corner, 2);
  await expect(windowOf(page)).toContainText('The corners are now exactly where the edges of the paper meet');
  const corners = page.locator('.photo-line.paper circle');
  const place = (i: number) => corners.nth(i).evaluate((c): Point => [Number(c.getAttribute('cx')), Number(c.getAttribute('cy'))]);
  const box = (await page.locator('.photo-stage').boundingBox())!;
  const drag = async (i: number, by: number) => {
    const [x, y] = await place(i);
    await page.mouse.move(box.x + x, box.y + y);
    await page.mouse.down();
    await page.mouse.move(box.x + x + by, box.y + y + by, { steps: 4 });
    await page.mouse.up();
  };
  const [first, third] = [await place(0), await place(2)];
  await page.locator('.photo-stage').focus();
  await page.keyboard.press('PageDown');
  for (let i = 0; i < 3; i++) await page.keyboard.press('ArrowRight');
  await expect(windowOf(page)).toContainText('The other corners are now exactly where the edges of the paper meet');
  near(await place(0), [first[0] + 3, first[1]], 0.2);
  // A hand that moves another one is not that exact, and is helped.
  await drag(2, 5);
  near(await place(2), third, 0.5);
  near(await place(0), [first[0] + 3, first[1]], 0.2);
  // Zoomed in it is.
  const [x, y] = await place(2);
  await page.mouse.move(box.x + x, box.y + y);
  for (let i = 0; i < 5; i++) await page.mouse.wheel(0, -100);
  await expect(windowOf(page).getByRole('button', { name: 'Whole photo' })).toBeEnabled();
  const zoomed = await place(2);
  await drag(2, 12);
  near(await place(2), [zoomed[0] + 12, zoomed[1] + 12], 0.5);
});

test('a piece photographed on a bed of known size keeps its place on it', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(drawing(30, 20));
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await openWindow(page);
  await choose(page, await photo(page));
  // The paper of the photo stands for the bed here, and a part of it for the piece.
  await windowOf(page).getByLabel('What in the photo has a size that you know?').selectOption('rectangle');
  for (const corner of sheet(A4, [-60, 0], 6)) await click(page, corner);
  await expect(windowOf(page)).toContainText('Type both sides above.');
  await windowOf(page).getByLabel('One side of the rectangle').fill('297');
  await windowOf(page).getByLabel('The other side of the rectangle').fill('210');
  await expect(windowOf(page).getByRole('checkbox', { name: 'The piece lies on it' })).toBeChecked();
  await next(page).click();
  await windowOf(page).getByRole('radio', { name: 'Points' }).check();
  const [c, s] = [Math.cos(6 * Math.PI / 180), Math.sin(6 * Math.PI / 180)];
  const place = ([x, y]: Point): Point => [-60 + c * (x - 148.5) - s * (y - 105), s * (x - 148.5) + c * (y - 105)];
  // 100 × 60 mm, 50 mm from the left side of the rectangle and 40 mm from its bottom.
  const draw = async (...ring: Point[]) => {
    for (const p of ring) await click(page, place(p));
    await windowOf(page).getByRole('button', { name: 'Close the line' }).click();
  };
  await draw([50, 40], [150, 40], [150, 100], [50, 100]);
  await expect(windowOf(page).getByRole('alert')).toHaveCount(0);
  await next(page).click();
  await expect(windowOf(page)).toContainText('on a sheet of 297 × 210 mm');
  await windowOf(page).getByRole('button', { name: 'Back' }).click();
  // Another one goes 30 mm over the left side: the machine does not reach that.
  await windowOf(page).getByRole('button', { name: 'Take everything out and begin again' }).click();
  await draw([-30, 40], [150, 40], [150, 100], [-30, 100]);
  const alert = windowOf(page).getByRole('alert');
  await expect(alert).toContainText('The piece goes over the border of the rectangle. Only what lies on the rectangle is used.');
  await next(page).click();
  near(numbers(await windowOf(page).locator('.photo-size').innerText()), [150, 60], 3);
  await windowOf(page).getByRole('button', { name: 'Use this outline' }).click();
  const { width_mm, height_mm, outline_mm } = (await projectIn(page)).request.sheets[0];
  expect([width_mm, height_mm]).toEqual([297, 210]);
  near(bounds(outline_mm![0].outer), [0, 40, 150, 100], 2);
  await page.getByLabel('Time').fill('2');
  await nest(page);
  await expect(page.locator('.summary')).toContainText('1/1');
});

test('a rectangle that lies on the piece is no bed for it', async ({ page }) => {
  await page.goto('/');
  await openWindow(page);
  await choose(page, await photo(page));
  await windowOf(page).getByLabel('What in the photo has a size that you know?').selectOption('rectangle');
  await windowOf(page).getByLabel('One side of the rectangle').fill('297');
  await windowOf(page).getByLabel('The other side of the rectangle').fill('210');
  for (const corner of sheet(A4, [-60, 0], 6)) await click(page, corner);
  await next(page).click();
  await windowOf(page).getByRole('radio', { name: 'Points' }).check();
  for (const corner of [...LEFTOVER, LEFTOVER[0]]) await click(page, corner);
  await windowOf(page).getByRole('button', { name: 'The rectangle lies on the piece' }).click();
  await expect(windowOf(page).getByRole('alert')).toHaveCount(0);
  await next(page).click();
  await expect(windowOf(page)).not.toContainText('on a sheet of');
  near(numbers(await windowOf(page).locator('.photo-size').innerText()), [640, 420], 5);
});

test('files that are no photos are refused in plain words, and nothing reaches the page behind the window', async ({ page, browserName }) => {
  await page.goto('/');
  await openWindow(page);
  const alert = windowOf(page).getByRole('alert');
  const refused: [string, string, Buffer, string][] = [
    ['hide.svg', 'image/svg+xml', drawing(50, 50).buffer, 'hide.svg was not opened. It is a drawing, not a photo.'],
    ['scan.pdf', 'application/pdf', Buffer.from('%PDF-1.4\n'), 'It is a PDF. Save the page as a JPEG or PNG picture'],
    ['IMG_1234.HEIC', 'image/heic', Buffer.from('\0\0\0\x18ftypheic\0\0\0\0mif1heic', 'latin1'), 'It is a HEIC photo, as iPhones save them'],
    ['notes.jpg', 'image/jpeg', Buffer.from('no picture at all'), 'This browser cannot read it as a picture.'],
    ['dot.png', 'image/png', Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64'), 'It has only 1 × 1 pixels'],
  ];
  for (const [name, mimeType, buffer, words] of refused) {
    await choose(page, { name, mimeType, buffer });
    await expect(alert).toContainText(words);
  }
  // Dropped and pasted files are for the window as well.
  const part = (name: string) => page.evaluateHandle(([text, name]) => {
    const data = new DataTransfer();
    data.items.add(new File([text], name, { type: 'image/svg+xml' }));
    return data;
  }, [drawing(50, 50).buffer.toString(), name]);
  await windowOf(page).dispatchEvent('drop', { dataTransfer: await part('dropped.svg') });
  await expect(alert).toContainText('dropped.svg was not opened.');
  // Firefox gives listeners an empty copy of a paste event made by a script.
  if (browserName !== 'firefox') {
    await windowOf(page).evaluate((dialog, data) => { dialog.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true })); }, await part('pasted.svg'));
    await expect(alert).toContainText('pasted.svg was not opened.');
  }
  await windowOf(page).getByRole('button', { name: 'Close' }).click();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(0);
});

test('a photo is shown the way the camera was held', async ({ page }) => {
  await page.goto('/');
  // Red on the left and blue on the right in the file, and the camera's note that it has to be turned to the right.
  const url = await page.evaluate(() => {
    const canvas = document.createElement('canvas');
    [canvas.width, canvas.height] = [600, 400];
    const context = canvas.getContext('2d')!;
    for (const [colour, x] of [['#e02020', 0], ['#2030e0', 300]] as const) { context.fillStyle = colour; context.fillRect(x, 0, 300, 400); }
    return canvas.toDataURL('image/jpeg', 0.95);
  });
  const plain = Buffer.from(url.split(',')[1], 'base64');
  const note = Buffer.from([0xff, 0xe1, 0, 34, ...Buffer.from('Exif\0\0'), ...Buffer.from('MM\0*'), 0, 0, 0, 8, 0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0]);
  await openWindow(page);
  await choose(page, { name: 'turned.jpg', mimeType: 'image/jpeg', buffer: Buffer.concat([plain.subarray(0, 2), note, plain.subarray(2)]) });
  await expect(page.locator('.photo-stage')).toBeVisible();
  const colour = (y: number) => page.locator('.photo-stage > canvas').evaluate((c: HTMLCanvasElement, y) => {
    const [r, , b] = c.getContext('2d')!.getImageData(Math.round(c.width / 2), Math.round(c.height * y), 1, 1).data;
    return r > 150 && b < 90 ? 'red' : b > 150 && r < 90 ? 'blue' : `${r} ${b}`;
  }, y);
  await expect.poll(() => colour(0.2)).toBe('red');
  await expect.poll(() => colour(0.8)).toBe('blue');
});

test.describe('on a phone', () => {
  test.skip(({ browserName }) => browserName === 'firefox', 'only Chromium has fingers and phones for tests');
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test('the whole way is done with a finger, and nothing is wider than the screen', async ({ page }) => {
    await page.goto('/');
    await openWindow(page);
    await expect(windowOf(page)).toContainText('Take or choose a photo…');
    await choose(page, await photo(page));
    const tap = async (p: Point) => page.touchscreen.tap(...await onScreen(page, p));
    for (const corner of sheet(A4, [-60, 0], 6)) await tap(corner);
    await expect(windowOf(page)).toContainText('exactly where the edges of the paper meet');
    const fits = async () => {
      expect(await windowOf(page).evaluate((d) => [d, ...d.querySelectorAll('.photo-panel, .photo-head, .photo-foot')].every((e) => e.scrollWidth <= e.clientWidth))).toBe(true);
      const low = await windowOf(page).locator('button:visible:not(.link)').evaluateAll((all) => all.filter((b) => b.getBoundingClientRect().height < 30).map((b) => b.textContent));
      expect(low).toEqual([]);
    };
    await fits();
    await next(page).click();
    await tap([-250, -150]);
    await expect(windowOf(page)).toContainText('Bad spot 1', { timeout: 60_000 });
    await fits();
    await next(page).click();
    near(numbers(await windowOf(page).locator('.photo-size').innerText()), [640, 420], 5);
    await fits();
    await windowOf(page).getByRole('button', { name: 'Use this outline' }).click();
    await expect(page.locator('.sheet-messages')).toContainText('outline from leftover.jpg');
  });

  test('a second finger zooms, and the corner that the first one held is back in its place', async ({ page }) => {
    await page.goto('/');
    await openWindow(page);
    await choose(page, await photo(page));
    for (const corner of sheet(A4, [-60, 0], 6)) await page.touchscreen.tap(...await onScreen(page, corner));
    const held = page.locator('.photo-line.paper circle').first();
    const place = () => held.evaluate((c): Point => [Number(c.getAttribute('cx')), Number(c.getAttribute('cy'))]);
    const before = await place();
    const box = (await page.locator('.photo-stage').boundingBox())!;
    const [x, y] = [box.x + before[0], box.y + before[1]];
    const browser = await page.context().newCDPSession(page);
    const touch = (type: 'touchStart' | 'touchMove' | 'touchEnd', ...fingers: Point[]) => browser.send('Input.dispatchTouchEvent', { type, touchPoints: fingers.map(([x, y], id) => ({ x, y, id })) });
    await touch('touchStart', [x, y]);
    await touch('touchMove', [x + 20, y - 20]);
    await touch('touchMove', [x + 40, y - 40]);
    await expect.poll(async () => (await place())[0]).toBeGreaterThan(before[0] + 30);
    await touch('touchStart', [x + 40, y - 40], [x + 40, y + 20]);
    await touch('touchMove', [x + 40, y - 70], [x + 40, y + 50]);
    await touch('touchEnd');
    const whole = windowOf(page).getByRole('button', { name: 'Whole photo' });
    await expect(whole).toBeEnabled();
    await whole.click();
    near(await place(), before, 0.1);
    // It is no step for Undo either, which takes the last corner back.
    await windowOf(page).getByRole('button', { name: 'Undo' }).click();
    await expect(windowOf(page)).toContainText('1 more corner.');
  });
});
