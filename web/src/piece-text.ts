import { artworkPaths } from './engraving.js';
import { partGeometry } from './types.js';
import type { LibraryPart, PartLabel, PartName, Point, Polygon } from './types.js';

// Where the number and the name of a part can stand on a piece, so that they can be read: inside its outline and beside
// its holes, level or from the bottom up, and never upside down. A name that has no room is left out, and then the number.

/** One line of text on the screen: `size` in pixels. */
export interface Line { text: string; size: number; bold?: boolean }
/** The lines of a piece, one under the other around their middle: from the part's origin, in millimetres with Y up.
 * `angle` is the direction of the lines on the sheet, in degrees counter-clockwise. */
export interface PieceText { at: Point; angle: number; lines: Line[] }

/** Cells of the grid along each side of a part. A cell counts as free if the part covers it whole. */
const CELLS = 40;

/** The free cells of a part in a frame of its own, as the number of taken ones between the corner and each cell. */
interface Grid { x0: number; y0: number; cell: Point; taken: Uint16Array }

/** A part as text sees it. */
export interface Room {
  /** As it is drawn, and as it lies on its longer side if it is drawn askew: `angle` is that side's direction. `clear` has only
   * the cells that nothing is engraved in; a part without engraving has none. */
  frames: { angle: number; grid: Grid; clear?: Grid; size: Point }[];
  /** The largest circle inside it, for level text on a piece that lies askew. Looked for when one does. */
  circle?: { at: Point; radius: number };
}

const turning = (degrees: number) => {
  const [c, s] = [Math.cos((degrees * Math.PI) / 180), Math.sin((degrees * Math.PI) / 180)];
  return ([x, y]: Point): Point => [c * x - s * y, s * x + c * y];
};
/** An angle in degrees, above -180 and up to 180. */
const wrapped = (degrees: number) => degrees - 360 * Math.ceil(degrees / 360 - 0.5);

const boundsOf = (points: Point[]) => {
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const [x, y] of points) { x0 = Math.min(x0, x); y0 = Math.min(y0, y); x1 = Math.max(x1, x); y1 = Math.max(y1, y); }
  return [x0, y0, x1, y1];
};

function gridOf(polygons: Polygon[], engraved: Point[][]): Pick<Room['frames'][0], 'grid' | 'clear' | 'size'> {
  const [x0, y0, x1, y1] = boundsOf(polygons.flatMap((p) => p.outer));
  const size: Point = [Math.max(x1 - x0, 1e-9), Math.max(y1 - y0, 1e-9)];
  const cell: Point = [size[0] / CELLS, size[1] / CELLS];
  const free = new Uint8Array(CELLS * CELLS);
  const crossed = new Uint8Array(CELLS * CELLS);
  const inside = (n: number) => Math.min(CELLS - 1, Math.max(0, Math.floor(n)));
  /** Marks the cells that a line passes, and tells `meets` where it meets the middles of the rows. */
  const cross = (from: Point, to: Point, meets?: (row: number, x: number) => void) => {
    // In cells, the lower end first.
    let [ax, ay, bx, by] = [(from[0] - x0) / cell[0], (from[1] - y0) / cell[1], (to[0] - x0) / cell[0], (to[1] - y0) / cell[1]];
    if (ay > by) [ax, ay, bx, by] = [bx, by, ax, ay];
    const xAt = (y: number) => (by > ay ? ax + ((bx - ax) * (Math.min(by, Math.max(ay, y)) - ay)) / (by - ay) : ax);
    for (let j = inside(ay); j <= inside(by); j++) {
      const [p, q] = by > ay ? [xAt(j), xAt(j + 1)] : [ax, bx];
      for (let k = inside(Math.min(p, q)); k <= inside(Math.max(p, q)); k++) crossed[j * CELLS + k] = 1;
    }
    if (meets) for (let j = Math.max(0, Math.ceil(ay - 0.5)); j < CELLS && j + 0.5 < by; j++) meets(j, xAt(j + 0.5));
  };
  for (const polygon of polygons) {
    const crossings: number[][] = Array.from({ length: CELLS }, () => []);
    for (const ring of [polygon.outer, ...polygon.holes]) ring.forEach((from, i) => cross(from, ring[(i + 1) % ring.length], (j, x) => crossings[j].push(x)));
    crossings.forEach((at, j) => {
      at.sort((a, b) => a - b);
      for (let i = 0; i + 1 < at.length; i += 2) {
        for (let k = Math.max(0, Math.ceil(at[i] - 0.5)); k < CELLS && k + 0.5 < at[i + 1]; k++) free[j * CELLS + k] = 1;
      }
    });
  }
  const counted = (): Grid => {
    const wide = CELLS + 1;
    const taken = new Uint16Array(wide * wide);
    for (let j = 0; j < CELLS; j++) for (let k = 0; k < CELLS; k++) {
      const own = free[j * CELLS + k] && !crossed[j * CELLS + k] ? 0 : 1;
      taken[(j + 1) * wide + k + 1] = own + taken[j * wide + k + 1] + taken[(j + 1) * wide + k] - taken[j * wide + k];
    }
    return { x0, y0, cell, taken };
  };
  const grid = counted();
  if (!engraved.length) return { grid, size };
  for (const line of engraved) line.forEach((to, i) => cross(line[Math.max(0, i - 1)], to));
  return { grid, clear: counted(), size };
}

/** What is engraved on a part, its label too, as straight lines between the ends of its curves: near enough to write beside it. */
function engravedOn(part: LibraryPart, label?: PartLabel): Point[][] {
  const all = [...artworkPaths(part), ...(label ? [{ d: label.path, matrix: [1, 0, 0, 1, 0, 0] as const }] : [])];
  return all.flatMap(({ d, matrix: [a, b, c, e, x, y] }) => {
    const lines: Point[][] = [];
    for (const [, kind, numbers] of d.matchAll(/([A-Za-z])([^A-Za-z]*)/g)) {
      // The last two numbers of a command are where it ends.
      const [u, v] = (numbers.match(/-?[\d.]+(?:e[-+]?\d+)?/gi) ?? []).map(Number).slice(-2);
      if (v === undefined) continue;
      const at: Point = [a * u + c * v + x, b * u + e * v + y];
      if (kind === 'M') lines.push([at]);
      else lines[lines.length - 1]?.push(at);
    }
    return lines;
  });
}

/** Whether the part covers these cells whole. */
const covers = ({ taken }: Grid, i: number, j: number, across: number, up: number) => {
  const wide = CELLS + 1;
  return taken[(j + up) * wide + i + across] - taken[j * wide + i + across] - taken[(j + up) * wide + i] + taken[j * wide + i] === 0;
};

/** The place for a box of this size that is nearest to the middle of the part, or null. */
function spot(grid: Grid, width: number, height: number): Point | null {
  const { x0, y0, cell } = grid;
  const middle = CELLS / 2;
  const [w, h] = [width / cell[0], height / cell[1]];
  if (w > CELLS || h > CELLS) return null;
  const from = (n: number) => Math.floor(middle - n / 2 + 1e-9);
  if (covers(grid, from(w), from(h), Math.ceil(middle + w / 2 - 1e-9) - from(w), Math.ceil(middle + h / 2 - 1e-9) - from(h))) {
    return [x0 + middle * cell[0], y0 + middle * cell[1]];
  }
  const [across, up] = [Math.max(1, Math.ceil(w - 1e-9)), Math.max(1, Math.ceil(h - 1e-9))];
  let best: Point | null = null, nearest = Infinity;
  for (let j = 0; j + up <= CELLS; j++) for (let i = 0; i + across <= CELLS; i++) {
    const far = ((i + across / 2 - middle) * cell[0]) ** 2 + ((j + up / 2 - middle) * cell[1]) ** 2;
    if (far < nearest && covers(grid, i, j, across, up)) { nearest = far; best = [x0 + (i + across / 2) * cell[0], y0 + (j + up / 2) * cell[1]]; }
  }
  return best;
}

/** The middle and the radius of the largest circle in a part, to the size of a cell. */
function circleIn({ x0, y0, cell, taken }: Grid): NonNullable<Room['circle']> {
  const isTaken = (i: number, j: number) => i < 0 || j < 0 || i >= CELLS || j >= CELLS || !covers({ x0, y0, cell, taken }, i, j, 1, 1);
  const [free, rim]: [number, number][][] = [[], []];
  for (let j = -1; j <= CELLS; j++) for (let i = -1; i <= CELLS; i++) {
    if (!isTaken(i, j)) free.push([i, j]);
    else if (!isTaken(i - 1, j) || !isTaken(i + 1, j) || !isTaken(i, j - 1) || !isTaken(i, j + 1)) rim.push([i, j]);
  }
  // From the middle on: a large circle found early spares a closer look at most others.
  const out = ([i, j]: [number, number]) => (i - CELLS / 2) ** 2 + (j - CELLS / 2) ** 2;
  free.sort((a, b) => out(a) - out(b));
  let best = { at: [x0, y0] as Point, radius: 0 };
  const gap = (n: number, size: number) => Math.max(0, Math.abs(n) - 0.5) * size;
  for (const [i, j] of free) {
    let nearest = Infinity;
    for (const [a, b] of rim) {
      nearest = Math.min(nearest, Math.hypot(gap(a - i, cell[0]), gap(b - j, cell[1])));
      if (nearest <= best.radius) break;
    }
    if (nearest > best.radius && nearest < Infinity) best = { at: [x0 + (i + 0.5) * cell[0], y0 + (j + 0.5) * cell[1]], radius: nearest };
  }
  return best;
}

/** The direction, from 0 to 90 degrees, along which the smallest box around the points lies. */
function slant(points: Point[]): { angle: number; filled: number } {
  const area = (degrees: number) => {
    const [x0, y0, x1, y1] = boundsOf(points.map(turning(-degrees)));
    return (x1 - x0) * (y1 - y0);
  };
  let best = 0;
  for (const step of [5, 1]) {
    const around = best;
    for (let d = step === 5 ? 0 : around - 4; d < (step === 5 ? 90 : around + 5); d += step) if (area(d) < area(best)) best = d;
  }
  return { angle: wrapped(best), filled: area(best) / area(0) };
}

const rooms = new WeakMap<LibraryPart | PartLabel, Room>();

/** What a part has room for, beside the label that the files write on it. It is looked at once: a drawing does not change. */
export function roomOf(part: LibraryPart, label?: PartLabel): Room {
  let room = rooms.get(label ?? part);
  if (!room) {
    const polygons = partGeometry(part);
    const engraved = engravedOn(part, label);
    const frames: Room['frames'] = [{ angle: 0, ...gridOf(polygons, engraved) }];
    const outline = polygons.flatMap((p) => p.outer);
    const few = outline.filter((_, i) => i % Math.ceil(outline.length / 200) === 0);
    // A part that fills the box around it does not lie askew in it.
    const { angle, filled } = part.area_mm2 >= 0.8 * frames[0].size[0] * frames[0].size[1] ? { angle: 0, filled: 1 } : slant(few);
    if (angle && filled < 0.8) {
      const askew = (ring: Point[]) => ring.map(turning(-angle));
      frames.push({ angle, ...gridOf(polygons.map((p) => ({ outer: askew(p.outer), holes: p.holes.map(askew) })), engraved.map(askew)) });
    }
    room = { frames };
    rooms.set(label ?? part, room);
  }
  return room;
}

/** Height of capitals and digits per font size. */
export const CAP = 0.72;
/** Room around the text, between two lines, and around the smallest number where a strip is too flat for more, in pixels. */
const AIR = 2, BETWEEN = 4, TIGHT = 1;
/** Font sizes that are tried, in pixels: the first only where there is room to spare, and the last can still be read. */
const NUMBER = [20, 14, 11, 9], NAME = [14, 12, 10];
/** How much room the largest wants: more than it takes, or it would shout from every small piece. */
const SPARE = 2.2;

/** The ways to write a part, the best first: in each group those of one size. `width` measures a text in pixels at one pixel of font size. */
function ways({ number, name }: Pick<PartName, 'number' | 'name'>, width: (text: string, bold: boolean) => number) {
  const around = (air: number, all: Line[]) => {
    const spare = all[0].size === NUMBER[0] || (!all[0].bold && all[0].size === NAME[0]) ? SPARE : 1;
    return { lines: all, width: spare * (Math.max(...all.map((l) => width(l.text, !!l.bold) * l.size)) + 2 * air),
      // The last line of a name can reach below its foot.
      height: spare * (all.reduce((sum, l) => sum + CAP * l.size, (all.length - 1) * BETWEEN) + 2 * air) };
  };
  const lines = (...all: Line[]) => around(AIR, all);
  const [n, words] = [String(number), name.trim()];
  const cut = [...words.matchAll(/[ _\-–·:]+/g)].map((m) => m.index + (m[0].includes(' ') ? 0 : m[0].length))
    .sort((a, b) => Math.abs(a - words.length / 2) - Math.abs(b - words.length / 2))[0];
  const named = !words || words === n ? [] : NAME.map((size, i) => [
    lines({ text: n, size: NUMBER[i], bold: true }, { text: words, size }),
    lines({ text: `${n} ${words}`, size }),
    ...(cut && words.length > 9 ? [lines({ text: n, size: NUMBER[i], bold: true }, { text: words.slice(0, cut).trim(), size }, { text: words.slice(cut).trim(), size })] : []),
  ]);
  const alone = (size: number): Line[] => [{ text: n, size, bold: true }];
  return { named, numbers: [...NUMBER.map((size) => [around(AIR, alone(size))]), [around(TIGHT, alone(NUMBER[NUMBER.length - 1]))]] };
}

/** The number and the name on a piece that is turned by `degrees` after it was `mirrored`, at `scale` pixels per
 * millimetre; null where not even the number has room. */
export function textOn(room: Room, { degrees, mirrored }: { degrees: number; mirrored: boolean }, scale: number, name: Pick<PartName, 'number' | 'name'>,
  width: (text: string, bold: boolean) => number): PieceText | null {
  const smallest = NUMBER[NUMBER.length - 1] * CAP + 2 * TIGHT;
  if (Math.max(...room.frames.map(({ size }) => Math.min(...size))) * scale < smallest) return null;
  /** Each frame has two directions for a line of text: along it and across it, as they lie on the sheet. */
  const directions = room.frames.flatMap(({ grid, clear, angle }) => [0, 90].map((across) => {
    const own = angle + across;
    const on = wrapped(degrees + (mirrored ? 180 - own : own));
    // The same line read from its other end.
    const upright = on > 90 + 0.01 ? on - 180 : on <= -90 + 0.01 ? on + 180 : on;
    return { grid, clear, angle, across, on: Math.abs(upright) < 0.01 ? 0 : upright };
  })).sort((a, b) => Math.abs(a.on) - Math.abs(b.on));
  const turn = turning(degrees);
  const place = ([x, y]: Point) => turn([mirrored ? -x : x, y]);
  const level = directions[0].on === 0;
  const circle = level ? undefined : (room.circle ??= circleIn(room.frames[0].clear ?? room.frames[0].grid));
  type Way = ReturnType<typeof ways>['named'][0][0];
  const found = (group: Way[], over: 'clear' | 'grid', which = directions): PieceText | null => {
    // A piece that lies askew is easier to read level.
    const round = circle && group.find((way) => Math.hypot(way.width, way.height) / 2 / scale <= circle.radius);
    if (round) return { at: place(circle!.at), angle: 0, lines: round.lines };
    for (const { [over]: grid, angle, across, on } of which) for (const way of group) {
      const [w, h] = [way.width / scale, way.height / scale];
      const at = grid && (across ? spot(grid, h, w) : spot(grid, w, h));
      if (at) return { at: place(turning(angle)(at)), angle: on, lines: way.lines };
    }
    return null;
  };
  const { named, numbers } = ways(name, width);
  // Beside what is engraved on it, if there is room for that. A 6 or a 9 on its side is easily taken for the other, so numbers alone lie level.
  for (const over of ['clear', 'grid'] as const) {
    for (const group of named) { const text = found(group, over); if (text) return text; }
    for (const which of [directions.slice(0, 1), directions]) for (const group of numbers) { const text = found(group, over, which); if (text) return text; }
  }
  return null;
}
