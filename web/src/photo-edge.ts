import { contains, distance, simplified } from './photo-geometry.js';
import type { Point } from './types.js';

// What a photo shows, from its pixels alone: where the edge of the piece runs, and where exactly the paper ends.
// Everything here is a proposal, drawn over the photo for the person to check.

/** A picture as its pixels: red, green, blue and opacity, row by row, as a canvas gives them. */
export interface Pixels { data: Uint8ClampedArray; width: number; height: number }

/** A picture made smaller: lightness and two differences of colour, `k` pixels of the large one in each of its own. */
interface Small { planes: [Float32Array, Float32Array, Float32Array]; width: number; height: number; k: number }

function madeSmall({ data, width: w, height: h }: Pixels, longest: number): Small {
  const k = Math.max(1, Math.max(w, h) / longest);
  const [width, height] = [Math.max(1, Math.floor(w / k)), Math.max(1, Math.floor(h / k))];
  const planes: Small['planes'] = [new Float32Array(width * height), new Float32Array(width * height), new Float32Array(width * height)];
  // A few pixels of each square are enough for its mean.
  const step = Math.max(1, Math.floor(k / 3));
  for (let y = 0, i = 0; y < height; y++) for (let x = 0; x < width; x++, i++) {
    let r = 0, g = 0, b = 0, n = 0;
    const [v1, u1] = [Math.max(Math.floor(y * k) + 1, Math.floor((y + 1) * k)), Math.max(Math.floor(x * k) + 1, Math.floor((x + 1) * k))];
    for (let v = Math.floor(y * k); v < v1; v += step) for (let u = Math.floor(x * k); u < u1; u += step) {
      const at = 4 * (v * w + u);
      r += data[at]; g += data[at + 1]; b += data[at + 2]; n++;
    }
    planes[0][i] = (r + g + b) / 3 / n;
    planes[1][i] = (r - g) / n;
    planes[2][i] = ((r + g) / 2 - b) / n;
  }
  return { planes, width, height, k };
}

// ---- Which colours belong to the piece ----

/** Colours are counted in boxes, this many each way. */
const BOXES = 32;

/** The box of the colour of a pixel. */
function boxOf({ planes: [l, a, b] }: Small, i: number): number {
  const at = (v: number) => (v < 0 ? 0 : v >= BOXES ? BOXES - 1 : Math.floor(v));
  return at(l[i] / 8) + BOXES * (at(a[i] / 5 + BOXES / 2) + BOXES * at(b[i] / 5 + BOXES / 2));
}

/**
 * The share of each box among the pixels, each of which counts as much as `weight` says. Neighbouring boxes count a
 * little too, and those that are only lighter or darker much more: no light falls evenly.
 */
function shares(boxes: ArrayLike<number>, weight: (i: number) => number): Float32Array {
  let share = new Float32Array(BOXES ** 3);
  let sum = 0;
  for (let i = 0; i < boxes.length; i++) { const w = weight(i); share[boxes[i]] += w; sum += w; }
  for (const [next, rounds] of [[1, 8], [BOXES, 2], [BOXES * BOXES, 2]]) for (let round = 0; round < rounds; round++) {
    const old = share;
    share = new Float32Array(old.length);
    for (let i = 0; i < old.length; i++) {
      const at = Math.floor(i / next) % BOXES;
      share[i] = (2 * old[i] + old[at > 0 ? i - next : i] + old[at < BOXES - 1 ? i + next : i]) / 4;
    }
  }
  return share.map((v) => v / (sum || 1));
}

// ---- The cheapest line ----

/**
 * The best line between the piece and what is around it. `u` says for each pixel how much it belongs to the piece, and
 * is made better in place for the pixels `at`. Of all ways to draw the line the cheapest is taken: a pixel in the piece
 * costs its `lean`, and a step of the line costs less where the picture changes. (The method of Chambolle and Pock for
 * the continuous minimal cut.) `known` is 1 for pixels that surely are in the piece, -1 for those that surely are not.
 */
function cut({ planes: [l, a, b], width, height }: Small, lean: Float32Array, known: Int8Array, u: Float32Array, at: Uint32Array, rounds: number) {
  const n = width * height;
  const [px, py, ahead, step] = [new Float32Array(n), new Float32Array(n), Float32Array.from(u), new Float32Array(n)];
  // Where the next pixel in the row and the one below are, or the pixel itself at the border.
  const [right, below] = [at.map((i) => (i % width < width - 1 ? i + 1 : i)), at.map((i) => (i + width < n ? i + width : i))];
  const change = (i: number, j: number) => (l[i] - l[j]) ** 2 + (a[i] - a[j]) ** 2 + (b[i] - b[j]) ** 2;
  // The usual change from one pixel to the next. What changes more is an edge.
  let usual = 0;
  for (let j = 0; j < at.length; j++) usual += change(at[j], below[j]) / at.length;
  for (let j = 0; j < at.length; j++) step[at[j]] = 0.03 + 0.97 * Math.exp(-Math.max(change(at[j], right[j]), change(at[j], below[j])) / (usual || 1));
  const pace = 1 / Math.sqrt(8);
  for (let round = 0; round < rounds; round++) {
    for (let j = 0; j < at.length; j++) {
      const i = at[j];
      const x = px[i] + pace * (ahead[right[j]] - ahead[i]);
      const y = py[i] + pace * (ahead[below[j]] - ahead[i]);
      const over = Math.sqrt(x * x + y * y) / step[i];
      px[i] = over > 1 ? x / over : x;
      py[i] = over > 1 ? y / over : y;
    }
    for (let j = 0; j < at.length; j++) {
      const i = at[j];
      const flow = px[i] - (i % width ? px[i - 1] : 0) + py[i] - (i >= width ? py[i - width] : 0);
      const next = known[i] ? (known[i] + 1) / 2 : Math.max(0, Math.min(1, u[i] + pace * (flow - lean[i])));
      ahead[i] = 2 * next - u[i];
      u[i] = next;
    }
  }
}

// ---- From pixels to a line ----

/** Marks with `mark` all pixels that hang together with one of `from` and are marked `was` like them; how many. */
function spread(marks: Uint8Array, width: number, from: readonly number[], was: number, mark: number): number {
  const open: number[] = [];
  const add = (i: number) => { if (marks[i] === was) { marks[i] = mark; open.push(i); } };
  from.forEach(add);
  let count = 0;
  for (; open.length; count++) {
    const i = open.pop()!;
    if (i % width) add(i - 1);
    if (i % width < width - 1) add(i + 1);
    add(i - width); add(i + width);
  }
  return count;
}

/** Unmarks the pixels marked `mark` where they are thinner than 5: a joint between two planks is no part of a hide. */
function thicken(marks: Uint8Array, width: number, mark: number) {
  let now = marks.map((v) => (v === mark ? 1 : 0));
  // Twice smaller by two pixels, in the rows and in the columns, and twice larger again.
  for (const [step, all] of [[1, 1], [width, 1], [1, 0], [width, 0]]) {
    const old = now;
    now = old.map((v, i) => (all ? v & old[i - step] & old[i + step] & old[i - 2 * step] & old[i + 2 * step] : v | old[i - step] | old[i + step] | old[i - 2 * step] | old[i + 2 * step]));
  }
  now.forEach((v, i) => { if (marks[i] === mark && !v) marks[i] = 0; });
}

/**
 * The line around the pixels marked `mark`, clockwise as seen, from `first`, the first of them row by row. It runs
 * between the last pixel inside and the first outside, where `u` passes a half.
 */
function lineAround(marks: Uint8Array, mark: number, u: Float32Array, width: number, first: number): Point[] {
  const height = marks.length / width;
  const at = (x: number, y: number) => (x >= 0 && x < width && y >= 0 && y < height ? y * width + x : -1);
  const inside = (x: number, y: number) => marks[at(x, y)] === mark;
  const ways = [[1, 0], [0, 1], [-1, 0], [0, -1]];
  const line: Point[] = [];
  let [x, y, way] = [first % width, Math.floor(first / width), 0];
  do {
    const [[dx, dy], [ox, oy]] = [ways[way], ways[(way + 3) % 4]];
    const [here, there] = [u[at(x, y)], u[at(x + ox, y + oy)]];
    const share = (here - 0.5) / (here - there);
    const t = share > 0 && share < 1 ? share : 0.5;
    line.push([x + 0.5 + t * ox, y + 0.5 + t * oy]);
    if (inside(x + dx + ox, y + dy + oy)) { x += dx + ox; y += dy + oy; way = (way + 3) % 4; }
    else if (inside(x + dx, y + dy)) { x += dx; y += dy; }
    else way = (way + 1) % 4;
  } while (way || y * width + x !== first);
  return line;
}

// ---- The edge of the piece ----

/** What is known about a picture. */
export interface Hints {
  /** Clicked as part of the piece, and as no part of it. */
  piece: readonly Point[]; other: readonly Point[];
  /** The corners of the sheets of paper that lie on the piece. */
  papers: readonly (readonly Point[])[];
}

/** An outline and the holes in it, in pixels of the picture. */
export interface Edge { outline: Point[]; spots: Point[][] }

const middleOf = (ring: readonly Point[]) => [0, 1].map((k) => ring.reduce((sum, p) => sum + p[k], 0) / ring.length) as Point;

/**
 * A line of single pixels as an outline with few points, each where the straight lines that fit best on its two sides
 * meet: so the noise of the pixels goes and corners stay sharp.
 */
function drawnThrough(line: readonly Point[], tolerance: number): Point[] {
  const kept = simplified(line, tolerance);
  const at = kept.map((p) => line.indexOf(p));
  /** The best straight line from the kept point `i` to the next: a point on it and its direction. */
  const lines = at.map((from, i) => {
    const to = at[(i + 1) % at.length] + (i === at.length - 1 ? line.length : 0);
    const own = Array.from({ length: to - from + 1 }, (_, k) => line[(from + k) % line.length]);
    // Close to a corner the line is already round.
    const inner = own.length > 12 ? own.slice(3, -3) : own;
    const [mx, my] = middleOf(inner);
    let [xx, xy, yy] = [0, 0, 0];
    for (const [x, y] of inner) { xx += (x - mx) ** 2; xy += (x - mx) * (y - my); yy += (y - my) ** 2; }
    const angle = Math.atan2(2 * xy, xx - yy) / 2;
    return [mx, my, Math.cos(angle), Math.sin(angle)];
  });
  return kept.map((p, i) => {
    const [[ax, ay, ac, as], [bx, by, bc, bs]] = [lines[(i + lines.length - 1) % lines.length], lines[i]];
    const across = ac * bs - as * bc;
    const t = ((bx - ax) * bs - (by - ay) * bc) / across;
    const meet: Point = [ax + t * ac, ay + t * as];
    if (Math.abs(across) > 0.05 && distance(meet, p) < 3 * tolerance) return meet;
    // Nearly one line: the middle between the places on both.
    const [s, u] = [(p[0] - ax) * ac + (p[1] - ay) * as, (p[0] - bx) * bc + (p[1] - by) * bs];
    return [(ax + s * ac + bx + u * bc) / 2, (ay + s * as + by + u * bs) / 2];
  });
}

/** The longest side of the pictures in which the edge is looked for, one after the other. */
const LEVELS = [180, 360, 720, 1440];

/**
 * The outline of the piece that the hints point at, or null. The colours of the piece are to begin with those around
 * the paper and the clicks, and the colours of the rest those along the border of the picture; both are learned again
 * from each answer. A small picture gives the shape, and larger ones the exact line, each looked at only along the line
 * that the one before has found.
 */
export function findEdge(picture: Pixels, { piece: clicked, other, papers }: Hints): Edge | null {
  let small = madeSmall(picture, LEVELS[0]);
  let u: Float32Array = new Float32Array(small.width * small.height).fill(0.5);
  let [piece, rest]: Float32Array[] = [];
  const middles = papers.map(middleOf);
  const pixel = ([x, y]: Point) => Math.min(small.height - 1, Math.floor(y / small.k)) * small.width + Math.min(small.width - 1, Math.floor(x / small.k));
  const place = (i: number): Point => [(i % small.width + 0.5) * small.k, (Math.floor(i / small.width) + 0.5) * small.k];

  for (const longest of LEVELS) {
    const first = longest === LEVELS[0];
    if (!first && small.k <= 1) break;
    let at: Uint32Array;
    if (first) at = Uint32Array.from(u, (_, i) => i);
    else {
      const { width: w, height: h, k } = small;
      const near = new Uint8Array(w * h);
      for (let y = 0, i = 0; y < h; y++) for (let x = 0; x < w; x++, i++) {
        const side = u[i] >= 0.5;
        if ((x === w - 1 || (u[i + 1] >= 0.5) === side) && (y === h - 1 || (u[i + w] >= 0.5) === side)) continue;
        for (let v = Math.max(0, y - 2); v <= Math.min(h - 1, y + 3); v++) near.fill(1, v * w + Math.max(0, x - 2), v * w + Math.min(w, x + 4));
      }
      small = madeSmall(picture, longest);
      const old = u;
      u = new Float32Array(small.width * small.height);
      const list: number[] = [];
      for (let y = 0, i = 0; y < small.height; y++) for (let x = 0; x < small.width; x++, i++) {
        const c = Math.min(h - 1, Math.floor((y + 0.5) * small.k / k)) * w + Math.min(w - 1, Math.floor((x + 0.5) * small.k / k));
        if (old[c] >= 0.5) u[i] = 1;
        if (near[c]) list.push(i);
      }
      at = Uint32Array.from(list);
    }
    const n = u.length;
    const [known, lean, boxes] = [new Int8Array(n), new Float32Array(n), at.map((i) => boxOf(small, i))];
    for (const i of at) if (papers.some((paper) => contains(paper, place(i)))) known[i] = 1;
    for (const p of other) known[pixel(p)] = -1;
    for (const p of clicked) known[pixel(p)] = 1;
    const wide = Math.max(picture.width, picture.height) / 20;
    const settle = (rounds: number) => {
      const weight = 0.25 * LEVELS[0] / longest;
      at.forEach((i, j) => {
        let sum = Math.max(-3, Math.min(3, Math.log((rest[boxes[j]] + 3e-6) / (piece[boxes[j]] + 3e-6))));
        // A click says something about what is around it, whatever its colour.
        for (const p of clicked) sum -= 4 * Math.exp(-((distance(p, place(i)) / wide) ** 2) / 2);
        for (const p of other) sum += 4 * Math.exp(-((distance(p, place(i)) / wide) ** 2) / 2);
        lean[i] = weight * sum;
      });
      cut(small, lean, known, u, at, rounds);
    };
    if (!first) { settle(60); continue; }

    // 1 where the colours of the piece are to be learned, 2 where those of the rest are.
    const sure = Uint8Array.from(u, (_, i) => {
      const p = place(i);
      if (other.some((q) => distance(p, q) < wide / 2)) return 2;
      if (clicked.some((q) => distance(p, q) < wide / 2)) return 1;
      if (papers.some((paper, r) => {
        const from = (by: number): Point => [middles[r][0] + (p[0] - middles[r][0]) / by, middles[r][1] + (p[1] - middles[r][1]) / by];
        return contains(paper, from(1.55)) && !contains(paper, from(1.12));
      })) return 1;
      const [x, y] = [i % small.width, Math.floor(i / small.width)];
      return Math.min(x, y, small.width - 1 - x, small.height - 1 - y) < 3 ? 2 : 0;
    });
    [piece, rest] = [1, 2].map((mark) => shares(boxes, (i) => (sure[i] === mark ? 1 : 0)));
    for (let turn = 0; turn < 6; turn++) {
      const before = u.map((v) => (v >= 0.5 ? 1 : 0));
      settle(100);
      [piece, rest] = [1, 2].map((mark) => shares(boxes, (i) => (sure[i] ? (sure[i] === mark ? 4 : 0) : !known[i] && (u[i] >= 0.5) === (mark === 1) ? 1 : 0)));
      if (turn && u.reduce((sum, v, i) => sum + (before[i] === (v >= 0.5 ? 1 : 0) ? 0 : 1), 0) < n / 2000) break;
    }
  }

  const { width, height, k } = small;
  const marks = Uint8Array.from(u, (v) => (v >= 0.5 ? 1 : 0));
  thicken(marks, width, 1);
  if (spread(marks, width, [...clicked, ...middles].map(pixel), 1, 2) < 100) return null;
  // What hangs together with the border is around the piece. What does not are holes.
  const border: number[] = [];
  for (let x = 0; x < width; x++) border.push(x, (height - 1) * width + x);
  for (let y = 0; y < height; y++) border.push(y * width, y * width + width - 1);
  spread(marks, width, border, 0, 3);
  // A line this exact is as good as the eye, and has few enough points to be corrected by hand.
  const drawn = (mark: number, from: number) => drawnThrough(lineAround(marks, mark, u, width, from), 2.5).map(([x, y]): Point => [x * k, y * k]);
  const outline = drawn(2, marks.indexOf(2));
  if (isMadeUp(picture, outline)) return null;
  const spots: Point[][] = [];
  for (let i = marks.indexOf(0); i >= 0; i = marks.indexOf(0, i)) {
    if (spread(marks, width, [i], 0, 4) > marks.length / 20000) spots.push(drawn(4, i));
    spread(marks, width, [i], 4, 5);
  }
  return { outline, spots };
}

// ---- How clear an edge is ----

/** The mean colour around a point, `r` pixels each way. */
function colourAt({ data, width, height }: Pixels, [x, y]: Point, r: number): number[] {
  const sum = [0, 0, 0];
  let n = 0;
  for (let v = Math.max(0, Math.round(y) - r); v <= Math.min(height - 1, Math.round(y) + r); v++) {
    for (let u = Math.max(0, Math.round(x) - r); u <= Math.min(width - 1, Math.round(x) + r); u++, n++) for (const k of [0, 1, 2]) sum[k] += data[4 * (v * width + u) + k];
  }
  return sum.map((v) => v / n);
}

/** Whether the two sides of a line look so alike that nobody can say from the pixels that the edge runs there. */
export function isFaint(picture: Pixels, a: Point, b: Point): boolean {
  const length = distance(a, b);
  const off = Math.max(picture.width, picture.height) / 250;
  const across: Point = [off * (b[1] - a[1]) / length, off * (a[0] - b[0]) / length];
  const steps = Math.max(1, Math.round(length / off));
  const differences = Array.from({ length: steps }, (_, i) => {
    const t = (i + 0.5) / steps;
    const [x, y] = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
    const [p, q] = [1, -1].map((side) => colourAt(picture, [x + side * across[0], y + side * across[1]], Math.round(off * 0.4)));
    return Math.hypot(p[0] - q[0], p[1] - q[1], p[2] - q[2]);
  }).sort((x, y) => x - y);
  return differences[steps >> 1] < 25;
}

/** Whether an outline is no more than the border of the picture, or runs mostly where nothing is to be seen. */
function isMadeUp(picture: Pixels, outline: readonly Point[]): boolean {
  const beside = ([x, y]: Point) => Math.min(x, y, picture.width - x, picture.height - y) < Math.max(picture.width, picture.height) / 100;
  let [clear, faint] = [0, 0];
  outline.forEach((a, i) => {
    const b = outline[(i + 1) % outline.length];
    if (beside(a) && beside(b)) return;
    if (isFaint(picture, a, b)) faint += distance(a, b); else clear += distance(a, b);
  });
  return clear <= 0.3 * (clear + faint);
}

// ---- Where exactly the paper ends ----

/** How light the picture is between its pixels. */
function lightAt({ data, width, height }: Pixels, x: number, y: number): number {
  const [u, v] = [Math.max(0, Math.min(width - 1.001, x - 0.5)), Math.max(0, Math.min(height - 1.001, y - 0.5))];
  const [i, j] = [Math.floor(u), Math.floor(v)];
  const at = (k: number) => data[k] + data[k + 1] + data[k + 2];
  const k = 4 * (j * width + i);
  const [s, t] = [u - i, v - j];
  return ((1 - t) * ((1 - s) * at(k) + s * at(k + 4)) + t * ((1 - s) * at(k + 4 * width) + s * at(k + 4 * width + 4))) / 3;
}

/**
 * The straight edge that runs near the line from `a` to `b`, at most `reach` pixels from it, as its distances from `a`
 * and from `b` to the right of the way there; null when there is none that is clear along most of the line.
 */
function edgeBeside(picture: Pixels, a: Point, b: Point, reach: number): [number, number] | null {
  const length = distance(a, b);
  const [dx, dy] = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
  const steps = Math.max(8, Math.min(120, Math.round(length / 3)));
  const found: { t: number; off: number }[][] = [[], []];
  for (let i = 0; i < steps; i++) {
    const t = 0.06 + 0.88 * (i + 0.5) / steps;
    const [x, y] = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
    // Across the line, half a pixel at a time, each the mean of three beside each other.
    const light = Array.from({ length: Math.ceil(4 * reach) + 9 }, (_, k) => {
      const off = k / 2 - reach - 2;
      return [-1.2, 0, 1.2].reduce((sum, s) => sum + lightAt(picture, x + s * dx - off * dy, y + s * dy + off * dx), 0) / 3;
    });
    // The steepest place where it gets darker to the right, and where it gets lighter.
    [-1, 1].forEach((way, side) => {
      const slope = (k: number) => way * (light[k + 2] + light[k + 1] - light[k - 1] - light[k - 2]);
      let best = 3;
      for (let k = 3; k < light.length - 3; k++) if (slope(k) > slope(best)) best = k;
      if (slope(best) < 16) return;
      const [l, m, r] = [slope(best - 1), slope(best), slope(best + 1)];
      found[side].push({ t, off: (best + (l - r) / (2 * (l - 2 * m + r) || 1)) / 2 - reach - 2 });
    });
  }
  let line: [number, number] | null = null;
  let most = 0.6 * steps;
  for (const places of found) {
    // The line that most of the places lie on, and then the best one through those.
    for (let i = 0; i < places.length; i += 2) for (let j = i + Math.ceil(places.length / 3); j < places.length; j += 2) {
      const [p, q] = [places[i], places[j]];
      const rise = (q.off - p.off) / (q.t - p.t);
      const on = places.filter(({ t, off }) => Math.abs(p.off + rise * (t - p.t) - off) < 0.8);
      if (on.length <= most) continue;
      most = on.length;
      const [mt, mo] = [on.reduce((sum, { t }) => sum + t, 0) / on.length, on.reduce((sum, { off }) => sum + off, 0) / on.length];
      const [up, down] = on.reduce(([s, u], { t, off }) => [s + (t - mt) * (off - mo), u + (t - mt) ** 2], [0, 0]);
      line = [mo - up / down * mt, mo + up / down * (1 - mt)];
    }
  }
  return line;
}

/**
 * The corners of a rectangle, moved to where its straight edges meet, for each corner whose two edges can be seen in
 * the picture no more than `reach` pixels from the lines between the corners; the others stay. `corners` go around.
 */
export function fittedCorners(picture: Pixels, corners: readonly Point[], reach: number): { corners: Point[]; exact: boolean[] } {
  let now = [...corners];
  let exact = now.map(() => false);
  for (const near of [reach, Math.max(4, reach / 3)]) {
    const lines = now.map((a, i) => {
      const b = now[(i + 1) % 4];
      const off = edgeBeside(picture, a, b, near);
      const length = distance(a, b);
      const at = (p: Point, d: number): Point => [p[0] - d * (b[1] - a[1]) / length, p[1] + d * (b[0] - a[0]) / length];
      return off && [at(a, off[0]), at(b, off[1])];
    });
    const next = now.map((p, i): Point | null => {
      const [before, after] = [lines[(i + 3) % 4], lines[i]];
      if (!before || !after) return null;
      const [[a, b], [c, d]] = [before, after];
      const across = (b[0] - a[0]) * (d[1] - c[1]) - (b[1] - a[1]) * (d[0] - c[0]);
      const t = ((c[0] - a[0]) * (d[1] - c[1]) - (c[1] - a[1]) * (d[0] - c[0])) / across;
      const meet: Point = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
      return distance(meet, p) < 2 * near ? meet : null;
    });
    exact = next.map((p) => p !== null);
    now = now.map((p, i) => next[i] ?? p);
  }
  return { corners: now, exact };
}
