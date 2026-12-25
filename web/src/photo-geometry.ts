import type { Point, Polygon } from './types.js';

// From a photo to millimetres, without the page. A picture is measured in its pixels, y down. What lies flat in it is a
// plane in millimetres, y up, as a sheet is. One perspective map leads from one to the other, and four corners of a
// rectangle with known sides are enough to find it.

/** A perspective map: a 3 × 3 matrix, row by row. */
export type Map3 = readonly number[];

export function through(m: Map3, [x, y]: Point): Point {
  const w = m[6] * x + m[7] * y + m[8];
  return [(m[0] * x + m[1] * y + m[2]) / w, (m[3] * x + m[4] * y + m[5]) / w];
}

/** The map that does `first` and then `second`. */
export const chained = (first: Map3, second: Map3): Map3 => [0, 3, 6].flatMap((r) => [0, 1, 2].map((c) => (
  second[r] * first[c] + second[r + 1] * first[c + 3] + second[r + 2] * first[c + 6])));

/** The way back, up to a factor, which a perspective map does not mind. */
export const inverse = ([a, b, c, d, e, f, g, h, i]: Map3): Map3 => (
  [e * i - f * h, c * h - b * i, b * f - c * e, f * g - d * i, a * i - c * g, c * d - a * f, d * h - e * g, b * g - a * h, a * e - b * d]);

/** The rectangle from 0, 0 to `width`, `height`, its corners anticlockwise from there, on these four points. */
function ontoQuad([p0, p1, p2, p3]: readonly Point[], width: number, height: number): Map3 {
  const [ax, ay, bx, by] = [p1[0] - p2[0], p1[1] - p2[1], p3[0] - p2[0], p3[1] - p2[1]];
  const [sx, sy] = [p0[0] - p1[0] + p2[0] - p3[0], p0[1] - p1[1] + p2[1] - p3[1]];
  const all = ax * by - bx * ay;
  const g = (sx * by - bx * sy) / all;
  const h = (ax * sy - sx * ay) / all;
  return [(p1[0] - p0[0] + g * p1[0]) / width, (p3[0] - p0[0] + h * p3[0]) / height, p0[0],
    (p1[1] - p0[1] + g * p1[1]) / width, (p3[1] - p0[1] + h * p3[1]) / height, p0[1], g / width, h / height, 1];
}

export const distance = (a: Point, b: Point) => Math.hypot(a[0] - b[0], a[1] - b[1]);
const turn = (a: Point, b: Point, c: Point) => (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);

/** Why four points cannot be the corners of a rectangle in a photo. */
export type NoRectangle = 'line' | 'between' | 'small';

/** Shorter sides than this, in pixels, say too little about the rest of the picture. */
const SHORTEST = 12;

/**
 * Four corners in whatever order they were put, now anticlockwise as they are seen, from the one at the bottom left:
 * the first two are the side that runs most to the right.
 */
export function inOrder(points: readonly Point[]): Point[] | NoRectangle {
  const middle: Point = [0, 1].map((k) => points.reduce((sum, p) => sum + p[k], 0) / 4) as Point;
  const ring = [...points].sort((a, b) => Math.atan2(middle[1] - a[1], a[0] - middle[0]) - Math.atan2(middle[1] - b[1], b[0] - middle[0]));
  const at = (i: number) => ring[(i + 4) % 4];
  if (ring.some((p, i) => distance(p, at(i + 1)) < SHORTEST)) return 'small';
  // How far each corner is from straight on: the sine of its angle. Seen anticlockwise is clockwise with y down.
  const bends = ring.map((p, i) => -turn(at(i - 1), p, at(i + 1)) / (distance(at(i - 1), p) * distance(p, at(i + 1))));
  if (Math.min(...bends) < -0.1) return 'between';
  if (Math.min(...bends) < 0.1) return 'line';
  const rightward = ring.map((_, i) => {
    const [dx, dy] = [0, 1].map((k) => at(i + 1)[k] + at(i + 2)[k] - at(i)[k] - at(i + 3)[k]);
    return dx / Math.hypot(dx, dy);
  });
  const first = rightward.indexOf(Math.max(...rightward));
  return [0, 1, 2, 3].map((i) => at(first + i));
}

/** What a photo is measured with: the way to millimetres and back. */
export interface Measure {
  toMm: Map3; toPicture: Map3;
  /** The corners it was found from, in order (`inOrder`), four for each rectangle; or the two ends of a known length. */
  marks: Point[];
  /** The sides of the first rectangle along x and y; null when only a length is known. */
  size: [number, number] | null;
  /** 0 when a camera can have seen these rectangles like this, and larger the less it can: see `strainOf`. */
  strain: number;
  /** How far the camera was from straight above, in degrees. */
  tilt: number;
  /** How far the corners of several rectangles are from where their sizes put them, in pixels; 0 with one. */
  off: number;
  /** The measure from the same marks, each a little elsewhere and all in the order in which they were given. */
  again: (marks: readonly Point[]) => Measure;
}

/**
 * How far a map is from what a camera does. Seen through a lens, the sides of a rectangle stay at right angles and keep
 * their lengths in space, for the right focal length. With another paper than the one that was chosen, with its sides
 * exchanged or with a corner that is not where the paper's is, they do not. The value is about the share by which one
 * side is too long for the other.
 */
function strainOf(toPicture: Map3, [cx, cy]: Point, diagonal: number): { strain: number; tilt: number } {
  const [u, v] = [0, 1].map((k) => [toPicture[k] - cx * toPicture[6 + k], toPicture[3 + k] - cy * toPicture[6 + k], toPicture[6 + k]]);
  let best = { strain: Infinity, tilt: 0 };
  // From a very wide lens to a very long one.
  for (let f = 0.35 * diagonal; f < 12 * diagonal; f *= 1.08) {
    const dot = (a: number[], b: number[]) => (a[0] * b[0] + a[1] * b[1]) / (f * f) + a[2] * b[2];
    const [uu, vv, uv] = [dot(u, u), dot(v, v), dot(u, v)];
    const strain = Math.hypot(Math.log(uu / vv) / 2, uv / Math.sqrt(uu * vv));
    if (strain < best.strain) {
      const upright = Math.abs(u[0] * v[1] - u[1] * v[0]) / (f * f) / Math.sqrt(uu * vv);
      best = { strain, tilt: Math.acos(Math.min(1, upright)) * 180 / Math.PI };
    }
  }
  return best;
}

/** `x` with `a` times `x` equal to `b`, for as many equations as unknowns (elimination with the largest pivot). */
function solved(a: number[][], b: number[]): number[] {
  const rows = a.map((row, i) => [...row, b[i]]);
  const n = rows.length;
  for (let k = 0; k < n; k++) {
    let pivot = k;
    for (let i = k + 1; i < n; i++) if (Math.abs(rows[i][k]) > Math.abs(rows[pivot][k])) pivot = i;
    [rows[k], rows[pivot]] = [rows[pivot], rows[k]];
    for (let i = k + 1; i < n; i++) {
      const by = rows[i][k] / rows[k][k];
      for (let j = k; j <= n; j++) rows[i][j] -= by * rows[k][j];
    }
  }
  const x: number[] = [];
  for (let k = n - 1; k >= 0; k--) x[k] = (rows[k][n] - rows[k].reduce((sum, v, j) => (j > k && j < n ? sum + v * x[j] : sum), 0)) / rows[k][k];
  return x;
}

/** The corners of a rectangle anticlockwise, from 0, 0. */
const cornersOf = ([w, h]: readonly [number, number]): Point[] => [[0, 0], [w, 0], [w, h], [0, h]];

/**
 * One map for several rectangles of known sides, each lying as it likes: the one with the smallest sum of squares
 * between the corners as seen and as they would be (Gauss and Newton). Unknown are the eight numbers of the map, and
 * the place and angle of every rectangle but the first. One small rectangle says little about what is far from it;
 * two or three, spread over the material, say it all. `off` is the largest distance left.
 */
function together(first: Map3, rings: readonly Point[][], sizes: readonly (readonly [number, number])[]): { toPicture: Map3; off: number } {
  const back = inverse(first);
  let map = first.map((v) => v / first[8]);
  /** Place and angle of each, to begin with as `first` sees them. */
  let places = rings.map((ring) => {
    const [[x, y], [u, v]] = ring.map((c) => through(back, c));
    return [x, y, Math.atan2(v - y, u - x)];
  });
  places[0] = [0, 0, 0];
  const corners = () => rings.flatMap((ring, r) => cornersOf(sizes[r]).map(([p, q], i) => {
    const [x, y, angle] = places[r];
    const [c, s] = [Math.cos(angle), Math.sin(angle)];
    const at: Point = [x + c * p - s * q, y + s * p + c * q];
    const seen = through(map, at);
    return { r, at, seen, missing: [ring[i][0] - seen[0], ring[i][1] - seen[1]] };
  }));
  const unknowns = 8 + 3 * (rings.length - 1);
  let left = Infinity;
  for (let round = 0; round < 20; round++) {
    const now = corners();
    const sum = now.reduce((all, { missing: [x, y] }) => all + x * x + y * y, 0);
    if (Math.abs(left - sum) < 1e-9 * sum || !Number.isFinite(sum)) break;
    left = sum;
    const normal = Array.from({ length: unknowns }, () => new Array<number>(unknowns).fill(0));
    const right = new Array<number>(unknowns).fill(0);
    for (const { r, at: [x, y], seen, missing } of now) for (const k of [0, 1]) {
      const w = map[6] * x + map[7] * y + 1;
      const slope = new Array<number>(unknowns).fill(0);
      [slope[3 * k], slope[3 * k + 1], slope[3 * k + 2]] = [x / w, y / w, 1 / w];
      [slope[6], slope[7]] = [-seen[k] * x / w, -seen[k] * y / w];
      if (r) {
        const [byX, byY] = [0, 1].map((n) => (map[3 * k + n] - seen[k] * map[6 + n]) / w);
        [slope[3 * r + 5], slope[3 * r + 6], slope[3 * r + 7]] = [byX, byY, byX * (places[r][1] - y) + byY * (x - places[r][0])];
      }
      for (let m = 0; m < unknowns; m++) if (slope[m]) {
        right[m] += slope[m] * missing[k];
        for (let n = 0; n < unknowns; n++) normal[m][n] += slope[m] * slope[n];
      }
    }
    // The unknowns differ by many powers of ten: each is counted in a unit of its own size.
    const unit = normal.map((row, m) => Math.sqrt(row[m]));
    const step = solved(normal.map((row, m) => row.map((v, n) => v / unit[m] / unit[n])), right.map((v, m) => v / unit[m])).map((v, m) => v / unit[m]);
    map = map.map((v, m) => (m < 8 ? v + step[m] : v));
    places = places.map((place, r) => place.map((v, m) => (r ? v + step[5 + 3 * r + m] : v)));
  }
  return { toPicture: map, off: Math.max(...corners().map(({ missing }) => Math.hypot(...missing))) };
}

/**
 * The measure from the corners of rectangles and the sides that belong to them. `order` says which of the points is
 * which corner, four for each, and `first` is the map to begin with where there are several.
 */
function measured(points: readonly Point[], order: readonly number[], sizes: readonly [number, number][], picture: readonly [number, number], first?: Map3): Measure {
  const marks = order.map((i) => points[i]);
  const rings = sizes.map((_, r) => marks.slice(4 * r, 4 * r + 4));
  const { toPicture, off } = first && rings.length > 1 ? together(first, rings, sizes) : { toPicture: ontoQuad(rings[0], ...sizes[0]), off: 0 };
  return { toPicture, toMm: inverse(toPicture), marks, size: sizes[0], off, again: (moved) => measured(moved, order, sizes, picture, toPicture),
    ...strainOf(toPicture, [picture[0] / 2, picture[1] / 2], Math.hypot(...picture)) };
}

/**
 * The measure that the corners of rectangles with sides `a` and `b` give, four corners each in any order. Which pair of
 * its sides is the long one follows from what a camera can see; for a single one `exchanged` turns that round.
 */
export function measureBy(rectangles: readonly (readonly Point[])[], [a, b]: readonly [number, number], picture: readonly [number, number], exchanged = false): Measure | NoRectangle {
  const points = rectangles.flat();
  const rings: Point[][] = [];
  for (const corners of rectangles) {
    const ring = inOrder(corners);
    if (typeof ring === 'string') return ring;
    rings.push(ring);
  }
  const orders = rings.map((ring, r) => ring.map((p) => 4 * r + rectangles[r].indexOf(p)));
  const ways: [number, number][] = [[a, b], [b, a]];
  const alone = orders.map((order) => {
    const [lying, standing] = ways.map((size) => measured(points, order, [size], picture));
    // Where a camera can have seen it either way, it is the one that was held more from above.
    const first = Math.abs(lying.strain - standing.strain) < 0.02 ? lying.tilt <= standing.tilt : lying.strain < standing.strain;
    return first !== exchanged ? lying : standing;
  });
  if (rings.length === 1) return alone[0];
  let best = { ...alone[0], off: Infinity };
  // What is far from a rectangle can look so wrong in its eyes that the way to the right map is not found from there, or
  // that a long side is taken for a short one. So each of them is asked, and what fits all of them best is taken.
  for (const { toMm, toPicture } of alone) {
    const flat = rings.map((ring) => ring.map((c) => through(toMm, c)));
    const sizes = flat.map(([p, q, , o]) => ways[(distance(p, q) > distance(p, o)) === (a > b) ? 0 : 1]);
    // The sheet lies along the first rectangle, whichever is asked.
    const [[x, y], [u, v]] = flat[0];
    const [c, s] = [(u - x) / distance(flat[0][0], flat[0][1]), (v - y) / distance(flat[0][0], flat[0][1])];
    const first = chained([c, -s, x, s, c, y, 0, 0, 1], toPicture);
    for (let other = -1; other < rings.length && best.off > Math.hypot(...picture) / 500; other++) {
      const measure = measured(points, orders.flat(), sizes.map((size, r) => (r === other ? [size[1], size[0]] : size)), picture, first);
      if (measure.off < best.off) best = measure;
    }
  }
  return best;
}

/** The measure of a picture from straight above, or a scan, in which these two points are `mm` apart. */
export function measureByLength(a: Point, b: Point, mm: number): Measure | NoRectangle {
  if (distance(a, b) < SHORTEST) return 'small';
  const by = (marks: readonly Point[]): Measure => {
    const scale = mm / distance(marks[0], marks[1]);
    const toMm = [scale, 0, 0, 0, -scale, 0, 0, 0, 1];
    return { toMm, toPicture: inverse(toMm), marks: [...marks], size: null, strain: 0, tilt: 0, off: 0, again: by };
  };
  return by([a, b]);
}

/** Points of the picture on the material; null when one of them lies beyond the horizon that these corners mean. */
export function onMaterial({ toMm: m, size, toPicture }: Measure, points: readonly Point[]): Point[] | null {
  const side = ([x, y]: Point) => m[6] * x + m[7] * y + m[8];
  const here = Math.sign(side(through(toPicture, size ? [size[0] / 2, size[1] / 2] : [0, 0])));
  return points.every((p) => side(p) * here > 1e-12) ? points.map((p) => through(m, p)) : null;
}

// ---- Outlines: closed rings of points, without the first again at the end ----

export function bounds(points: readonly Point[]): [number, number, number, number] {
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const [x, y] of points) { x0 = Math.min(x0, x); y0 = Math.min(y0, y); x1 = Math.max(x1, x); y1 = Math.max(y1, y); }
  return [x0, y0, x1, y1];
}

export function contains(ring: readonly Point[], [x, y]: Point): boolean {
  let inside = false;
  ring.forEach(([ax, ay], i) => {
    const [bx, by] = ring[(i + 1) % ring.length];
    if ((ay > y) !== (by > y) && x < ax + (y - ay) * (bx - ax) / (by - ay)) inside = !inside;
  });
  return inside;
}

/** The point of a line from `a` to `b` that is nearest to `p`. */
export function nearestOn(a: Point, b: Point, p: Point): Point {
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  const length = dx * dx + dy * dy;
  const t = length ? Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length)) : 0;
  return [a[0] + t * dx, a[1] + t * dy];
}

/**
 * Where a closed outline crosses or touches itself. The engine refuses such a sheet, and rightly: nobody can say what
 * is inside. `points` are on a grid, as `asSheet` puts them, so that touching is decided exactly.
 */
export function crossings(points: readonly Point[]): Point[] {
  const ring = points.filter((p, i) => distance(p, points[(i + 1) % points.length]) > 0);
  const n = ring.length;
  const found: Point[] = [];
  const add = (p: Point) => { if (!found.some((q) => distance(p, q) < 1e-6)) found.push(p); };
  const between = (a: Point, b: Point, p: Point) => Math.min(a[0], b[0]) <= p[0] && p[0] <= Math.max(a[0], b[0])
    && Math.min(a[1], b[1]) <= p[1] && p[1] <= Math.max(a[1], b[1]);
  for (let i = 0; i < n; i++) {
    const [a, b, after] = [ring[i], ring[(i + 1) % n], ring[(i + 2) % n]];
    // A line that runs back along the one before it.
    if (n > 2 && turn(a, b, after) === 0 && !between(a, after, b)) add(b);
    for (let j = i + 2; j < n; j++) {
      if (i === 0 && j === n - 1) continue;
      const [c, d] = [ring[j], ring[(j + 1) % n]];
      if (Math.max(a[0], b[0]) < Math.min(c[0], d[0]) || Math.max(c[0], d[0]) < Math.min(a[0], b[0])
        || Math.max(a[1], b[1]) < Math.min(c[1], d[1]) || Math.max(c[1], d[1]) < Math.min(a[1], b[1])) continue;
      const [abc, abd, cda, cdb] = [turn(a, b, c), turn(a, b, d), turn(c, d, a), turn(c, d, b)];
      if (abc === 0 && between(a, b, c)) add(c);
      else if (abd === 0 && between(a, b, d)) add(d);
      else if (cda === 0 && between(c, d, a)) add(a);
      else if (cdb === 0 && between(c, d, b)) add(b);
      else if (abc * abd < 0 && cda * cdb < 0) {
        const t = cda / (cda - cdb);
        add([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
      }
    }
  }
  return found;
}

/**
 * What of a ring lies where `side` is more than 0: nothing, one ring or several. A ring that does not cross itself
 * comes in and goes out in turns along the cut, so the first place where it goes out is joined to the first where it
 * comes in, the second to the second, and so on.
 */
function cutAlong(ring: readonly Point[], side: (p: Point) => number, along: 0 | 1): Point[][] {
  const n = ring.length;
  const first = ring.findIndex((p, i) => side(p) <= 0 && side(ring[(i + 1) % n]) > 0);
  if (first < 0) return side(ring[0]) > 0 ? [[...ring]] : [];
  const lines: Point[][] = [];
  for (let k = first; k < first + n; k++) {
    const [a, b] = [ring[k % n], ring[(k + 1) % n]];
    const [from, to] = [side(a), side(b)];
    const t = from / (from - to);
    const meet: Point = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
    if (from <= 0 && to > 0) lines.push([meet, b]);
    else if (from > 0) lines[lines.length - 1].push(to > 0 ? b : meet);
  }
  const inTurn = (end: 0 | -1) => lines.map((line, i) => ({ i, at: line.at(end)![along] })).sort((p, q) => p.at - q.at).map(({ i }) => i);
  const [into, out] = [inTurn(0), inTurn(-1)];
  const left = new Set(lines.keys());
  const rings: Point[][] = [];
  for (const start of left) {
    const whole: Point[] = [];
    for (let i = start; left.delete(i); i = into[out.indexOf(i)]) whole.push(...lines[i]);
    rings.push(whole);
  }
  return rings;
}

/** What of a ring lies on a rectangle from 0, 0, on the grid of sheets. A shred of less than 1 mm² is nothing. */
function cutTo(ring: readonly Point[], [width, height]: readonly [number, number]): Point[][] {
  const sides: ((p: Point) => number)[] = [([x]) => x, ([, y]) => y, ([x]) => width - x, ([, y]) => height - y];
  return sides.reduce<Point[][]>((rings, side, i) => rings.flatMap((r) => cutAlong(r, side, i % 2 ? 0 : 1)), [[...ring]])
    .map((r) => r.map((p) => p.map(onGrid) as Point).filter((p, i, all) => distance(p, all[(i + 1) % all.length]) > 0))
    .filter((r) => Math.abs(r.reduce((sum, p, i) => sum + turn([0, 0], p, r[(i + 1) % r.length]), 0)) > 2);
}

/** The two points of an outline that are farthest apart: what to measure on the real piece. */
export function farthest(points: readonly Point[]): [Point, Point] {
  let best: [Point, Point] = [points[0], points[0]];
  points.forEach((a, i) => { for (let j = i + 1; j < points.length; j++) if (distance(a, points[j]) > distance(...best)) best = [a, points[j]]; });
  // The one on the left first.
  return best[0][0] <= best[1][0] ? best : [best[1], best[0]];
}

/** The ring with only the points that it needs to stay within `tolerance` of itself (Douglas and Peucker). */
export function simplified(ring: readonly Point[], tolerance: number): Point[] {
  const n = ring.length;
  if (n < 4) return [...ring];
  const farFrom = (p: Point) => ring.reduce((far, q, i) => (distance(p, q) > distance(p, ring[far]) ? i : far), 0);
  // Two points far apart are surely corners. They cut the ring into two lines.
  const one = farFrom(ring[0]);
  const [i, j] = [one, farFrom(ring[one])].sort((x, y) => x - y);
  const keep = new Set([i, j]);
  const lines: [number, number][] = [[i, j], [j, i + n]];
  while (lines.length) {
    const [from, to] = lines.pop()!;
    let [far, at] = [tolerance, -1];
    for (let k = from + 1; k < to; k++) {
      const p = ring[k % n];
      const away = distance(p, nearestOn(ring[from % n], ring[to % n], p));
      if (away > far) { far = away; at = k; }
    }
    if (at >= 0) { keep.add(at % n); lines.push([from, at], [at, to]); }
  }
  return ring.filter((_, k) => keep.has(k));
}

// ---- How far off it can be ----

/** What is not exact in a photo. */
export interface Errors {
  /** How far each mark can be from the corner it stands for, and each point of the outline from the edge, in pixels. */
  marks: readonly number[]; points: readonly number[];
  /** The outline is scaled by a length measured on the real piece, so its size does not count. */
  scaled?: boolean;
  /** The outline stays where it lies on the rectangle. Without it, only its shape counts: the piece is laid under it. */
  fixed?: boolean;
}

/**
 * Lenses bend straight lines. Of a usual phone camera, which already corrects for it, this share of half the picture's
 * diagonal is left at the corners of the picture. Paper is cut to about the second share of its length.
 */
const LENS = 0.005;
const PAPER = 0.0015;

/** The ring moved and turned so that it lies on `onto`, point for point, as well as it goes. */
function laidOn(ring: readonly Point[], onto: readonly Point[]): Point[] {
  const middle = (points: readonly Point[]) => [0, 1].map((k) => points.reduce((sum, p) => sum + p[k], 0) / points.length);
  const [[ax, ay], [bx, by]] = [middle(ring), middle(onto)];
  let [c, s] = [0, 0];
  ring.forEach(([x, y], i) => {
    const [u, v] = onto[i];
    c += (x - ax) * (u - bx) + (y - ay) * (v - by);
    s += (x - ax) * (v - by) - (y - ay) * (u - bx);
  });
  const long = Math.hypot(c, s) || 1;
  return ring.map(([x, y]) => [bx + (c * (x - ax) - s * (y - ay)) / long, by + (s * (x - ax) + c * (y - ay)) / long]);
}

/**
 * How far the outline can be from the edge of the real piece where it is worst, in millimetres: in about 19 of 20
 * photos it is nearer. It follows from moving each mark a little and seeing how the outline moves, and from a lens that
 * bends a little. `outline` and `marks` are in the picture. It leaves out what no photo shows: material that is not
 * flat, and paper that lies higher or lower than the piece.
 */
export function doubt(measure: Measure, marks: readonly Point[], outline: readonly Point[],
  [width, height]: readonly [number, number], errors: Errors): number {
  const [one, other] = farthest(outline).map((p) => outline.indexOf(p));
  const seen = (m: readonly Point[], points: readonly Point[], onto?: readonly Point[]): Point[] | null => {
    const flat = onMaterial(measure.again(m), points);
    if (!flat || !onto) return flat;
    const scale = errors.scaled ? distance(onto[one], onto[other]) / distance(flat[one], flat[other]) : 1;
    const own = flat.map(([x, y]): Point => [x * scale, y * scale]);
    return errors.fixed ? own : laidOn(own, onto);
  };
  const base = seen(marks, outline);
  if (!base) return Infinity;
  const spread = base.map(() => 0);
  for (const [i, error] of errors.marks.entries()) for (const k of [0, 1]) {
    const moved = seen(marks.map((p, j): Point => (j === i ? [p[0] + (k ? 0 : error), p[1] + (k ? error : 0)] : p)), outline, base);
    if (!moved) return Infinity;
    moved.forEach((p, j) => { spread[j] += distance(p, base[j]) ** 2; });
  }
  // What the error of a point itself is on the material: more where the picture is seen from the side.
  const flat = seen(marks, outline)!;
  const own = [[1, 0], [0, 1]].map(([dx, dy]) => seen(marks, outline.map(([x, y], j): Point => [x + dx * errors.points[j], y + dy * errors.points[j]])) ?? flat)
    .reduce((sum, ring) => ring.map((p, j) => sum[j] + distance(p, flat[j]) ** 2 / 2), flat.map(() => 0));
  const half = Math.hypot(width, height) / 2;
  const bent = (points: readonly Point[], way: number) => points.map(([x, y]): Point => {
    const [u, v] = [x - width / 2, y - height / 2];
    const by = 1 + way * LENS * (u * u + v * v) / (half * half);
    return [width / 2 + u * by, height / 2 + v * by];
  });
  const lens = [1, -1].map((way) => seen(bent(marks, way), bent(outline, way), base));
  const [x0, y0, x1, y1] = bounds(base);
  // Of many points one is three times its usual error away; the marks move all of them together.
  return Math.max(...base.map((p, j) => Math.sqrt(4 * spread[j] + 9 * own[j]) + Math.max(...lens.map((ring) => (ring ? distance(ring[j], p) : Infinity)))))
    + (errors.scaled ? 1.5 * Math.sqrt(Math.max(own[one], own[other])) : PAPER * Math.hypot(x1 - x0, y1 - y0) / 2);
}

// ---- The sheet ----

/** The longest straight side of a ring, and the smallest turn, in radians, that makes it level or upright. */
export function straightSide(ring: readonly Point[]): { length: number; radians: number } {
  const [x0, y0, x1, y1] = bounds(ring);
  // A side that a hand has put three points on is one side.
  const plain = simplified(ring, 0.004 * Math.hypot(x1 - x0, y1 - y0));
  const sides = plain.map((p, i) => [p, plain[(i + 1) % plain.length]]);
  const [[ax, ay], [bx, by]] = sides.reduce((best, side) => (distance(side[0], side[1]) > distance(best[0], best[1]) ? side : best));
  const angle = Math.atan2(by - ay, bx - ax);
  return { length: Math.hypot(bx - ax, by - ay), radians: Math.round(angle / (Math.PI / 2)) * Math.PI / 2 - angle };
}

/** An outline and its bad spots as a sheet size has them, and the map that leads from the material to that sheet. */
export interface PhotoSheet { width_mm: number; height_mm: number; outline_mm: Polygon[]; defects_mm: Polygon[]; toSheet: Map3 }

/** Sheets are given to a hundredth of a millimetre. */
const onGrid = (v: number) => Math.round(v * 100) / 100;

/**
 * The outline as a sheet of its own: made larger by `scale`, turned by `radians`, and moved so that the rectangle
 * around it starts at 0, 0. With `bed` it stays where it lies on that rectangle, which is then the sheet: what goes over
 * its border is cut off, because the engine refuses an outline that is larger than its sheet.
 */
export function asSheet(outline: readonly Point[], spots: readonly (readonly Point[])[], { scale = 1, radians = 0, bed }: {
  scale?: number; radians?: number; bed?: readonly [number, number] | null } = {}): PhotoSheet {
  const [c, s] = [scale * Math.cos(radians), scale * Math.sin(radians)];
  const turned = [c, -s, 0, s, c, 0, 0, 0, 1];
  const [x0, y0] = bed ? [0, 0] : bounds(outline.map((p) => through(turned, p)));
  const toSheet = [c, -s, -x0, s, c, -y0, 0, 0, 1];
  const placed = (ring: readonly Point[]): Polygon => ({ outer: ring.map((p) => through(toSheet, p).map(onGrid) as Point), holes: [] });
  const whole = placed(outline);
  const [width_mm, height_mm] = bed ? bed.map(onGrid) : bounds(whole.outer).slice(2);
  // Of an outline that crosses itself nobody can say what lies on the rectangle: first it has to be mended.
  const outline_mm = bed && !crossings(whole.outer).length ? cutTo(whole.outer, [width_mm, height_mm]).map((outer): Polygon => ({ outer, holes: [] })) : [whole];
  return { width_mm, height_mm, outline_mm, defects_mm: spots.map(placed), toSheet };
}
