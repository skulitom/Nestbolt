import { asChosen, choicesOfAll } from './import-choices.js';
import { fitting, keptLayout, placementKey, renamed, usedSheets } from './edit.js';
import { partSize } from './fit.js';
import { drawingName, layerOf, nameTag } from './part-source.js';
import { partGeometry } from './types.js';
import { lengthText } from './units.js';
import type { Unit } from './units.js';
import type { Board, ImportSelection, Layout, Library, LibraryPart, NamedSize, NewerDrawing, Point, RequestPart, RequestSheet } from './types.js';

/** The cut layers that parts come from, in the order of the parts; empty with fewer than two, where there is nothing to
 * split, and when a part's layer is unknown. */
export function cutLayers(library: Library | null): { layer: string; parts: number }[] {
  if (!library || library.lightburn) return [];
  const known = new Set((library.imports ?? []).flatMap(({ report }) => (report.layers ?? []).map((l) => l.name)));
  const counts = new Map<string, number>();
  for (const part of library.parts) {
    const layer = layerOf(part);
    if (!known.has(layer)) return [];
    counts.set(layer, (counts.get(layer) ?? 0) + 1);
  }
  return counts.size > 1 ? [...counts].map(([layer, parts]) => ({ layer, parts })) : [];
}

/** The placements that stay where they are on a board: locked, or on a sheet that is already cut. */
export function heldOn({ result, locked, kept }: Pick<Board, 'result' | 'locked' | 'kept'>): Layout | null {
  const held = result ? keptLayout(result.layout, new Set(locked)) : kept;
  return held?.placements.length ? held : null;
}
/** `held` as a board without a result has it. */
const holding = (held: Layout, cut: Iterable<string>) => ({ kept: held, locked: held.placements.map(placementKey),
  cutSheets: [...cut].filter((id) => held.sheets.some((s) => s.id === id)) });

type Places = Pick<Board, 'result' | 'locked' | 'kept' | 'failed'>;
/** The drawings that wait for a readable version while copies of their parts are locked or already cut, and how many are. */
export function awaited(board: Places): { files: string[]; copies: number } {
  const waiting = new Map((board.failed?.parts ?? []).map((p) => [p.id, drawingName(p)]));
  const files = (heldOn(board)?.placements ?? []).flatMap((p) => waiting.get(p.part_id) ?? []);
  return { files: [...new Set(files)], copies: files.length };
}
/** A board whose unreadable drawings are left out: their parts give up the places that Nest would wait for. */
export function withoutAwaited<B extends Places & Pick<Board, 'cutSheets' | 'before'>>(board: B): B {
  if (!awaited(board).copies) return board;
  const waiting = new Set(board.failed!.parts.map((p) => p.id));
  const held = heldOn(board)!;
  const stays = usedSheets({ ...held, placements: held.placements.filter((p) => !waiting.has(p.part_id)) });
  return { ...board, result: null, before: undefined, ...holding(stays, board.cutSheets ?? []), kept: stays.placements.length ? stays : null };
}

export const stockId = (sheets: RequestSheet[], at: number) => sheets[at].id ?? `sheet-type-${at + 1}`;
/** `held` once only the sizes at the places `left` in the list are there: a sheet names its size by that place. */
export function restocked(held: Layout, sheets: RequestSheet[], left: number[]): Layout {
  const now = left.map((i) => sheets[i]);
  const ids = new Map(left.map((i, j) => [stockId(sheets, i), stockId(now, j)]));
  return { ...held, sheets: held.sheets.map((s) => ({ ...s, stock_id: ids.get(s.stock_id) ?? s.stock_id })) };
}

/** Sheets that are cut with parts of several layers. They show that the layers are one board, so the job stays one. */
export function cutAcrossLayers(job: Pick<Board, 'library' | 'result' | 'locked' | 'kept' | 'cutSheets' | 'failed'>): string[] {
  const layers = new Map([...job.library?.parts ?? [], ...job.failed?.parts ?? []].map((p) => [p.id, layerOf(p)]));
  const held = job.cutSheets?.length ? heldOn(job) : null;
  return (job.cutSheets ?? []).filter((id) =>
    new Set(held?.placements.filter((p) => p.sheet_id === id).map((p) => layers.get(p.part_id))).size > 1);
}

/** One board per cut layer: its parts, the sheets and settings as they are now, and its share of what stays in place. */
export function splitBoards(all: Board): Board[] {
  const { request, failed, cutSheets = [] } = all;
  const library = all.library!;
  const held = heldOn(all);
  const layers = cutLayers(library).map(({ layer }) => layer);
  return layers.map((layer, at) => {
    // The parts of a drawing that failed wait on their own board, or on the first.
    const isHere = (p: LibraryPart) => (layers.includes(layerOf(p)) ? layerOf(p) === layer : !at);
    const parts = library.parts.filter(isHere);
    const waiting = (failed?.parts ?? []).filter(isHere);
    const ids = new Set([...parts, ...waiting].map((p) => p.id));
    const placements = held?.placements.filter((p) => ids.has(p.part_id)) ?? [];
    const own = held && usedSheets({ ...held, placements });
    // Sheets that another board has used are not there for this one.
    const elsewhere = held?.sheets.filter((s) => !own!.sheets.includes(s)).map((s) => s.stock_id) ?? [];
    const counts = request.sheets.map((s, i) => (s.count ? s.count - elsewhere.filter((id) => id === stockId(request.sheets, i)).length : Infinity));
    const some = counts.flatMap((n, i) => (n > 0 ? [i] : []));
    const left = some.length ? some : [0];
    return { label: layer, at, library: { ...library, parts }, result: null,
      request: { ...request, parts: request.parts.filter((p) => ids.has(p.id)),
        sheets: left.map((i) => (some.length && counts[i] < Infinity ? { ...request.sheets[i], count: counts[i] } : request.sheets[i])) },
      failed: { ...failed, parts: waiting, asked: (failed?.asked ?? []).filter((p) => ids.has(p.id)) },
      // What stays in place is on the sheets as they are now, so only a board without any takes over another's.
      ...(own?.placements.length ? holding(restocked(own, request.sheets, left), cutSheets) : { fresh: true }) };
  });
}

const isFrom = (part: LibraryPart, file: string) => drawingName(part) === file;
const isMirrored = (id: string) => id.endsWith('-mirrored');

/** Points this close, in mm, are one: a drawing holds few decimals, so moving a part rounds each of its points anew. */
const near = ([ax, ay]: Point, [bx, by]: Point, within = 2e-4) => Math.abs(ax - bx) < within && Math.abs(ay - by) < within;
/** Whether two lists hold the same things, in any order. */
function alike<T>(a: T[], b: T[], same: (a: T, b: T) => boolean): boolean {
  const left = [...b];
  return a.length === b.length && a.every((x) => { const at = left.findIndex((y) => same(x, y)); if (at >= 0) left.splice(at, 1); return at >= 0; });
}
/** One closed line, whichever of its points comes first. */
const sameRing = (a: Point[], b: Point[]) => a.length === b.length && b.some((_, from) => a.every((p, i) => near(p, b[(from + i) % b.length])));
/** `of` a part, worked out once. */
function once<T>(of: (part: LibraryPart) => T): (part: LibraryPart) => T {
  const known = new WeakMap<LibraryPart, { value: T }>();
  return (part) => { const { value } = known.get(part) ?? { value: of(part) }; known.set(part, { value }); return value; };
}
const place = ({ bounds_mm: [x0, y0] }: LibraryPart): Point => [x0, y0];
/** A part's closed lines, from the corner of its box. */
const rings = once((part) => {
  const [x0, y0] = place(part);
  // A circle can end on the point that it starts from.
  const ring = (points: Point[]) => points.map(([x, y]): Point => [x - x0, y - y0]).filter((p, i, all) => !near(p, all.at(i - 1)!));
  return partGeometry(part).map((p) => ({ outer: ring(p.outer), holes: p.holes.map(ring) }));
});
/** Whether two parts have one outline, wherever they are in their drawings. */
const sameOutline = (a: LibraryPart, b: LibraryPart) => a === b || (near(partSize(a), partSize(b))
  && alike(rings(a), rings(b), (p, q) => sameRing(p.outer, q.outer) && alike(p.holes, q.holes, sameRing)));
const NUMBER = /-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/gi;
const withoutNumbers = (svg: string) => svg.replace(/"[^"]*"/g, (value) => value.replace(NUMBER, '#'));
/** The text on a part (under ''), and the marks of each engraving layer without the numbers that say where they are. */
const marks = once((part) => {
  const layers = new Map<string, string>();
  for (const { svg, layer = '' } of part.artwork?.elements ?? []) {
    const mark = layer ? withoutNumbers(svg)
      : svg.startsWith('<text') ? svg.replace(/<[^>]*>/g, ' ').trim() : '';
    if (mark) layers.set(layer, `${layers.get(layer) ?? ''}${mark}\n`);
  }
  return layers;
});
interface Mark { shape: string; points: Point[] }
/** What each engraving layer has on a part: lines with their points from the corner of its box, in mm, and by its letters
 * alone what the engine left as text. */
const engraved = once((part) => {
  const [x0, y0] = place(part);
  const layers = new Map<string, Mark[]>();
  for (const { svg, layer, transform: [a, b, c, d, e, f] } of part.artwork?.elements ?? []) {
    if (!layer) continue;
    const path = /^<path d="([^"]*)"/.exec(svg)?.[1];
    const points: Point[] = [];
    const shape = path?.replace(/([A-Z])([^A-Z]*)/g, (_, command: string, rest: string) => {
      const n = (rest.match(NUMBER) ?? []).map(Number);
      if (command === 'A') {
        const [rx, ry, , large, sweep] = n.splice(0, 5);
        points.push([rx * Math.hypot(a, b), ry * Math.hypot(a, b)]);
        command += `${large}${sweep}`;
      }
      for (let i = 0; i + 1 < n.length; i += 2) points.push([a * n[i] + c * n[i + 1] + e - x0, b * n[i] + d * n[i + 1] + f - y0]);
      return command;
    });
    if (!layers.has(layer)) layers.set(layer, []);
    layers.get(layer)!.push({ shape: shape ?? withoutNumbers(svg), points });
  }
  return layers;
});
const sameMark = (a: Mark, b: Mark) => a.shape === b.shape && a.points.length === b.points.length && a.points.every((p, i) => near(p, b.points[i], 0.01));
/** Name tags share an outline: with another name or engraving, a part is not the same one. Undefined when they cannot be
 * compared: text becomes lines once it is engraved. `alikeIn` tells for a file that its version before had the same
 * engraving choices, so that no mark differs because of those. */
type EngravedAlike = (file: string) => boolean;
function sameMarks(a: LibraryPart, b: LibraryPart, alikeIn: EngravedAlike): boolean | undefined {
  const [one, other] = [nameTag(a), nameTag(b)];
  if (one && other && one !== other) return false;
  const [m, n] = [marks(a), marks(b)];
  if (m.size && m.size === n.size && [...m.keys()].every((layer) => n.has(layer))) {
    return m.get('') === n.get('') && [...engraved(a)].every(([layer, lines]) => alike(lines, engraved(b).get(layer) ?? [], sameMark));
  }
  if ((m.size || n.size) && alikeIn(drawingName(b))) return false;
  // Lines without their numbers can be alike: they only tell that two parts differ.
  if ([...m].some(([layer, mark]) => layer && n.has(layer) && n.get(layer) !== mark)) return false;
  return (!!one && one === other) || (!m.size && !n.size) || undefined;
}
/** A part's file, layer and outline tell the parts of two versions of a drawing apart, where ids cannot: those only count
 * the parts of one version. */
const samePart = (a: LibraryPart, b: LibraryPart) => drawingName(a) === drawingName(b) && drawnOn(a) === drawnOn(b) && sameOutline(a, b);
/** The layer, or the name of an SVG element; not the number that an element without a name got from its place in the file. */
const drawnOn = (part: LibraryPart) => layerOf(part).replace(/^(path|rect|circle|ellipse|polygon|polyline|line|g|use)-\d+$/, '');

/** Whether a part is the only one of its outline, before and now; worked out once for each. */
const aloneIn = (...lists: LibraryPart[][]) => once((part) => lists.every((all) => all.filter((p) => samePart(p, part)).length === 1));

/** For the parts of a drawing imported again, the id each had before: that of the same outline, name and engraving, and
 * among several of those, of the one in its place in the drawing. A part with a new outline is taken for the one that had
 * its id only while the others all keep their numbers. */
export function earlierIds(parts: LibraryPart[], before: LibraryPart[], engravedAlike: EngravedAlike = () => false): Map<string, string> {
  const left = new Map(before.map((p) => [p.id, p]));
  const found = new Map<string, string>();
  const take = (match: (part: LibraryPart) => LibraryPart | undefined) => parts.forEach((p) => {
    const was = found.has(p.id) ? undefined : match(p);
    if (was) { found.set(p.id, was.id); left.delete(was.id); }
  });
  const alone = aloneIn(parts, before);
  const isIt = (was: LibraryPart, p: LibraryPart, here = false) => samePart(was, p) && (sameMarks(was, p, engravedAlike) ?? (here || alone(p)));
  take((p) => [...left.values()].find((was) => near(place(was), place(p)) && isIt(was, p, true)));
  take((p) => { const was = left.get(p.id); return was && isIt(was, p) ? was : undefined; });
  take((p) => [...left.values()].find((was) => isIt(was, p)));
  if (parts.length === before.length && [...found].every(([id, was]) => id === was)) take((p) => left.get(p.id));
  return found;
}

/** Adds to `was` the parts that a drawing has once more, read again with another choice: what is kept as marking is no hole any
 * more, so only the outside of the part around it tells that it is the same. */
export function addSameOutside(was: Map<string, string>, parts: LibraryPart[], before: LibraryPart[]) {
  const taken = new Set(was.values()), left = before.filter((p) => !taken.has(p.id));
  for (const p of parts) {
    const at = was.has(p.id) ? -1 : left.findIndex((q) => drawingName(q) === drawingName(p) && drawnOn(q) === drawnOn(p)
      && near(place(q), place(p)) && alike(rings(q), rings(p), (a, b) => sameRing(a.outer, b.outer)));
    if (at >= 0) was.set(p.id, left.splice(at, 1)[0].id);
  }
}

/** A part's id with the first free number. */
function unusedId(id: string, taken: Set<string>): string {
  const [, stem, mirrored = ''] = /^(.*?)(?:-\d+)?(-mirrored)?$/.exec(id)!;
  let n = 1;
  while (taken.has(`${stem}-${n}`) || taken.has(`${stem}-${n}-mirrored`)) n++;
  taken.add(`${stem}-${n}${mirrored}`);
  return `${stem}-${n}${mirrored}`;
}

/** The second row of a drawn part, by the id of the first: `joinBoards` keeps one for each board's rules. Two parts of one
 * drawing never lie in one place. */
export function secondRows(parts: LibraryPart[]): Map<string, string> {
  const rows = new Map<string, string>();
  parts.forEach((p, i) => {
    const first = parts.slice(0, i).find((q) => near(place(q), place(p)) && !rows.has(q.id) && samePart(q, p));
    if (first) rows.set(p.id, first.id);
  });
  return rows;
}
/** The parts of a drawing opened again, which brings each back once, with their second rows. `was` learns the new ids. */
export function withSecondRows(parts: LibraryPart[], rows: ReadonlyMap<string, string>, was: Map<string, string>, others: LibraryPart[]): LibraryPart[] {
  const taken = new Set([...parts, ...others].map((p) => p.id));
  const added = [...rows].flatMap(([row, first]) => {
    const part = parts.find((p) => was.get(p.id) === first);
    if (!part) return [];
    const id = unusedId(part.id, taken);
    was.set(id, row);
    return [{ after: part, row: { ...part, id } }];
  });
  return parts.flatMap((p) => [p, ...added.filter(({ after }) => after === p).map(({ row }) => row)]);
}

/** Where the parts of `before` are among the parts now, by their old ids, for the placements that stay in place: a part goes
 * on under its new id only with the outline and name it had, and where its engraving cannot be compared, only in its place
 * in the drawing or as the one part of its outline. `was` has the earlier id of each part now. */
export function stillDrawn(parts: LibraryPart[], before: LibraryPart[], was: ReadonlyMap<string, string>, engravedAlike: EngravedAlike = () => false): Map<string, { id: string; by: Point }> {
  const old = new Map(before.map((p) => [p.id, p]));
  const alone = aloneIn(parts, before);
  return new Map(parts.flatMap((p) => {
    const then = old.get(was.get(p.id) ?? '');
    return then && sameOutline(then, p) && (then === p || (sameMarks(then, p, engravedAlike) ?? (near(place(then), place(p)) || alone(p))))
      ? [[then.id, { id: p.id, by: [p.bounds_mm[0] - then.bounds_mm[0], p.bounds_mm[1] - then.bounds_mm[1]] as Point }] as const] : [];
  }));
}

/** Said when locked parts, or parts on sheets already cut, are not in the drawing any more as they were placed. */
export function freedText(before: LibraryPart[], layout: Layout, now: ReadonlyMap<string, unknown>, cut: ReadonlySet<string>): string[] {
  const texts = (done: boolean, what: string) => {
    const freed = before.filter((p) => !now.has(p.id)).map((part) => ({ part,
      quantity: layout.placements.filter((q) => q.part_id === part.id && cut.has(q.sheet_id) === done).length })).filter((p) => p.quantity);
    return [...new Set(freed.map(({ part }) => drawingName(part)))]
      .map((file) => `${file}: ${what}: ${copiesOf(freed.filter(({ part }) => isFrom(part, file)))}`);
  };
  return [...texts(true, 'these parts on sheets already cut are changed or gone in the drawing, so nothing on the list counts as cut for them'),
    ...texts(false, 'these locked parts are changed or gone in the drawing, so their places are free')];
}

/** A drawing's parts under ids that no part of another drawing has. The engine numbers them `<file stem>-<n>`, the same for
 * plate.svg and plate.dxf: the second one has its whole name in its ids. */
export function ownIds(library: Library, others: LibraryPart[]): Library {
  const stem = (id: string) => id.replace(/-\d+(-mirrored)?$/, '');
  const taken = new Set(others.map((p) => stem(p.id)));
  const [first] = library.parts;
  if (!first || library.lightburn || !taken.has(stem(first.id))) return library;
  let name = drawingName(first, library);
  while (taken.has(name)) name += '+';
  return { ...library, parts: library.parts.map((p) => ({ ...p, id: name + p.id.slice(stem(p.id).length) })) };
}

/** Tells one version of a drawing, in one unit, from another. Kept with a board's imports for the version its parts are from. */
export function fingerprint(text: string, { dxfUnitMm = 0, svgUnitMm = 0 }: ImportSelection = {}): string {
  let [a, b] = [0x811c9dc5, 0x1b873593];
  for (let i = 0; i < text.length; i++) {
    a = Math.imul(a ^ text.charCodeAt(i), 0x01000193);
    b = Math.imul(b ^ text.charCodeAt(i), 0x5bd1e995) + i | 0;
  }
  return `${text.length}-${(a >>> 0).toString(16)}-${(b >>> 0).toString(16)}-${dxfUnitMm || svgUnitMm}`;
}

type Copies = { part: LibraryPart; quantity: number }[];
const copiesText = (quantity: number) => `${quantity} copies`;
const copiesOf = (parts: Copies): string => {
  const names = parts.slice(0, 8).map(({ part, quantity }) => `${namedSizes([{ id: part.id, size_mm: partSize(part) }], 'mm')}${quantity > 1 ? `, ${copiesText(quantity)}` : ''}`);
  return `${names.join('; ')}${parts.length > 8 ? `; and ${parts.length - 8} more` : ''}`;
};
/** What an import said of the parts of a drawing, with what it takes to say it again: an answer or an option imports the
 * same version once more. */
export interface Said {
  file: string;
  text: string;
  /** The parts that went off the list, as they were asked for. */
  gone?: { part: LibraryPart; quantity: number; asked: RequestPart }[];
  /** The parts now that took over a number, by their ids, and what had it before. */
  changed?: { id: string; then: LibraryPart }[];
  /** What became of the parts that are gone, where an answer took them off the list: holes in the part around them, or marking
   * on it. It is only remembered, not said, when the question had told of them and nothing was asked for them. */
  fate?: 'hole' | 'marking' | 'silent';
}
/** Said when parts of the version before are in the list no more. */
export const goneSaid = (file: string, gone: NonNullable<Said['gone']>, fate?: Said['fate']): Said | null => (gone.length ? { file, gone, fate,
  text: fate === 'marking' ? `${file}: these parts lie inside what was kept and have holes of their own, so they are engraved now and off the list: ${copiesOf(gone)}`
    : fate ? `${file}: these parts lie inside what was kept, so they are holes in it now and off the list: ${copiesOf(gone)}`
    : `${file}: no part matches these of the earlier drawing any more, so they are off the list: ${copiesOf(gone)}` } : null);

/** Said when a part has another outline than the one whose number, quantity and settings it takes over: a correction, or
 * another drawing of the same name. `was` has the earlier id of each part. */
export function changedParts(parts: LibraryPart[], before: LibraryPart[], was: ReadonlyMap<string, string>): NonNullable<Said['changed']> {
  const old = new Map(before.map((p) => [p.id, p]));
  return parts.flatMap(({ id }) => { const then = old.get(was.get(id) ?? ''); return then && !isMirrored(id) ? [{ id, then }] : []; });
}
export function changedSaid(file: string, parts: LibraryPart[], pairs: NonNullable<Said['changed']>): Said | null {
  const size = (p: LibraryPart) => partSize(p).map((mm) => Number(lengthText(mm, 'mm', 1))).join(' × ');
  const current = new Map(parts.map((p) => [p.id, p]));
  const changed = pairs.flatMap(({ id, then }) => {
    const now = current.get(id);
    return now && isFrom(now, file) && !sameOutline(then, now) ? [{ id, then, name: size(now) === size(then) ? `${id} (${size(now)} mm) has another outline` : `${id} is ${size(now)} mm and was ${size(then)} mm` }] : [];
  });
  return changed.length ? { file, changed, text: `${file}: this drawing takes the place of the one that was open: ${changed.slice(0, 8).map(({ name }) => name).join('; ')}${
    changed.length > 8 ? `; and ${changed.length - 8} more` : ''}` } : null;
}

/** Of the parts that went off the list, those that are off it still, once the same version of the drawing is imported again.
 * One that is in its place in the drawing again, as after a layer is chosen once more, gets in `back` what was asked for it.
 * A mirror image comes back in the app only: then it is among the parts that were open `before` this import. */
export function stillGone(gone: NonNullable<Said['gone']>, parts: LibraryPart[], before: LibraryPart[], was: ReadonlyMap<string, string>, back: Map<string, RequestPart>): NonNullable<Said['gone']> {
  const free = parts.filter((p) => !was.has(p.id));
  return gone.filter(({ part, asked }) => {
    if (isMirrored(part.id)) return !before.some((p) => isMirrored(p.id) && near(place(part), place(p)) && samePart(part, p));
    // Its place, and not its outline alone: of two alike parts, each has its own quantity.
    const again = free.find((p) => !back.has(p.id) && near(place(part), place(p)) && samePart(part, p) && sameMarks(part, p, () => false) !== false);
    if (again) back.set(again.id, asked);
    return !again;
  });
}
/** The pairs of `changedSaid` with the ids that their parts have now. */
export const stillChanged = (changed: NonNullable<Said['changed']>, parts: LibraryPart[], was: ReadonlyMap<string, string>): NonNullable<Said['changed']> =>
  changed.flatMap(({ id, then }) => parts.filter((p) => was.get(p.id) === id).map((p) => ({ id: p.id, then })));

const onLayer = (board: Board, file: string, layer: string) =>
  !!board.library?.parts.some((p) => isFrom(p, file) && layerOf(p) === layer);
const has = (board: Board, file: string) => !!board.library?.imports?.some((i) => i.file === file);
/** Also when the board waits for a version of the drawing that can be read. */
const had = (board: Board, file: string) => has(board, file) || !!board.failed?.imports?.some((i) => i.file === file);

/** The parts of `file` that the board it is imported on takes, and the `rest`, which are for other boards. A drawing with
 * parts for this board, or that this board had before, is shared out by layer: a layer without a board goes to the first
 * board that meets it (`stray`). So is one that was opened `byLayer`, before the job was split, and let in after it. Any
 * other drawing comes whole, but for what a board already has from it by layer. */
export function partsFor(here: Board, others: Board[], file: string, parts: LibraryPart[], byLayer = false) {
  // One that came whole has a layer of its own here, also while its parts wait.
  const own = (layer: string) => layer === here.label || onLayer(here, file, layer) || !!here.failed?.parts.some((p) => isFrom(p, file) && layerOf(p) === layer);
  const shared = byLayer || had(here, file) || parts.some((p) => layerOf(p) === here.label);
  const isTheirs = (layer: string) => others.some((b) => (shared
    ? b.label === layer || onLayer(b, file, layer) : b.label === layer && had(b, file)));
  const taken = parts.filter((p) => own(layerOf(p)) || !isTheirs(layerOf(p)));
  const also = others.filter((b) => taken.some((p) => onLayer(b, file, layerOf(p))));
  return { taken, also: { boards: also.map((b) => b.label), parts: taken.filter((p) => also.some((b) => onLayer(b, file, layerOf(p)))) }, rest: parts.filter((p) => !taken.includes(p)), stray: shared ? taken.filter((p) => !own(layerOf(p))) : [] };
}

export const strayText = (file: string, stray: LibraryPart[], board: string): string =>
  `${file}: no board is for layer ${[...new Set(stray.map(layerOf))].join(', ')}, so these parts are on board ${board}: ${stray.map((p) => p.id).join(', ')}`;
export const alsoText = (file: string, parts: LibraryPart[], boards: string[]): string =>
  `${file}: ${parts.map((p) => p.id).join(', ')} also on board ${boards.join(', ')}; each board cuts its own copies`;
/** What an import said about one board, which no longer holds once its parts are with the others. */
const isOfBoard = (warning: string) => /: no board is for layer .*, so these parts are on board |: no part matches these of the earlier drawing any more, |: these (?:locked parts|parts on sheets already cut) are changed or gone in the drawing, |; each board cuts its own copies$/.test(warning);

type Import = NonNullable<Library['imports']>[number];

/** A board after drawings were imported on another one: it keeps its parts, and what differs for it in the drawings is
 * noted with its imports. `imported` has its parts as this board's own import options give them, and `rest` are the
 * parts that the other board did not take. */
export function withNewer<B extends Board>(board: B, imported: Library, rest: LibraryPart[]): B {
  const { library } = board;
  if (!library) return board;
  const without = (parts: LibraryPart[], those: LibraryPart[]): NamedSize[] => {
    const left = [...those];
    return parts.filter((p) => { const at = left.findIndex((q) => samePart(p, q)); if (at >= 0) left.splice(at, 1); return at < 0; })
      .map((p) => ({ id: p.id, size_mm: partSize(p) }));
  };
  const note = ({ file, ...of }: Import, from: LibraryPart[]) => {
    const had = library.parts.filter((p) => isFrom(p, file) && !isMirrored(p.id));
    const now = from.filter((p) => isFrom(p, file) && (layerOf(p) === board.label || onLayer(board, file, layerOf(p))));
    return { file, ...of, newer: [{ board: board.label, added: without(now, had), gone: without(had, now) }] };
  };
  const known = library.imports ?? [];
  // A drawing that is new to this board is noted only with parts for it.
  const first = (imported.imports ?? []).filter(({ file }) => !has(board, file))
    .map(({ file, report }) => note({ file, report }, rest)).filter(({ newer: [n] }) => n.added.length);
  return { ...board, library: { ...library, imports: [...known.map((i) => {
    const latest = imported.imports?.find(({ file }) => file === i.file);
    if (!latest) return i;
    // Its parts are from this very version: other import options are not a change in the drawing.
    const { newer: _, ...same } = i;
    return i.drawing && i.drawing === latest.drawing ? same : note(i, imported.parts);
  }), ...first] } };
}

/** The boards that a newer version of a drawing changes, for each drawing. */
export type Outdated = NewerDrawing & { file: string };
export const outdated = (libraries: (Library | null)[]): Outdated[] =>
  libraries.flatMap((l) => l?.imports ?? []).flatMap(({ file, newer }) => (newer ?? []).map((n) => ({ file, ...n })))
    .filter((n, i, all) => (n.added.length || n.gone.length) && all.findIndex((m) => m.file === n.file && m.board === n.board) === i);

/** "boards-2 (17 × 20 mm)", for up to eight parts. */
export const namedSizes = (parts: NamedSize[], unit: Unit): string => {
  const names = parts.slice(0, 8).map(({ id, size_mm: [w, h] }) => `${id} (${[w, h].map((mm) => Number(lengthText(mm, unit, 1))).join(' × ')} ${unit})`);
  return parts.length > 8 ? `${names.join(', ')} and ${parts.length - 8} more` : names.join(', ').replace(/, ([^,]*)$/, ' and $1');
};
/** "boards-2 (17 × 20 mm) is new, and boards-3 (60 × 50 mm) is gone" */
export const changesText = ({ added, gone }: Outdated, unit: Unit): string => [[added, 'new'] as const, [gone, 'gone'] as const]
  .flatMap(([parts, what]) => (parts.length ? `${namedSizes(parts, unit)} ${parts.length === 1 ? 'is' : 'are'} ${what}` : [])).join(', and ');

/** All parts of all boards together again, with the sheets and settings of `first`. Every part on a board's list stays:
 * two boards can use one id for different parts, once a drawing was imported again on one of them. What is locked or cut
 * on a board stays in place too, on sheets that the job has more of for it where they are not those of `first`. */
export function joinBoards(first: Board, others: Board[]) {
  const all = [first, ...others].sort((a, b) => a.at - b.at);
  const libraries = all.flatMap((b) => b.library ?? []);
  const parts = new Map<string, LibraryPart>();
  const wanted = new Map<string, RequestPart>();
  const taken = new Set(all.flatMap((b) => [...b.library?.parts ?? [], ...b.failed?.parts ?? []].map((p) => p.id)));
  const on = new Map<string, string>();
  const notes: string[] = [];
  // Kept pockets and engraving make another part of the same outline.
  const isSame = (a: LibraryPart, b: LibraryPart) => samePart(a, b) && JSON.stringify(a.artwork) === JSON.stringify(b.artwork);
  const settings = ({ rotations, allow_mirror, priority }: RequestPart) => JSON.stringify([rotations, allow_mirror, priority]);
  const sheets = [...first.request.sheets];
  const stays: Layout = { version: 1, units: 'mm', sheets: [], placements: [] };
  const cut: string[] = [];
  const listed = new Set<string>();
  /** How many copies of each part the boards so far ask for. */
  const copies = new Map<string, number>();
  for (const board of all) {
    const { library, request, label } = board;
    const failed = board.failed ?? { parts: [], asked: [] };
    const drawn = [...library?.parts ?? [], ...failed.parts];
    const asks = [...request.parts, ...failed.asked];
    const held = heldOn(board);
    // Copies that stay in place were placed by their own board's rotations and mirroring, so they keep those.
    const isHeldOtherwise = (id: string) => {
      const [there, here] = [wanted.get(id), asks.find((p) => p.id === id)];
      return !!there && !!here && settings(there) !== settings(here) && [held, stays].some((l) => l?.placements.some((p) => p.part_id === id));
    };
    const ids = new Map<string, string>();
    for (const part of drawn) {
      const there = parts.get(part.id);
      const original = isMirrored(part.id) ? part.id.slice(0, -'-mirrored'.length) : part.id;
      // A mirrored copy is named after its original.
      const id = original !== part.id && (ids.get(original) ?? original) !== original
        ? `${ids.get(original)}-mirrored`
        : there && (!isSame(there, part) || isHeldOtherwise(part.id)) ? unusedId(part.id, taken) : part.id;
      ids.set(part.id, id);
      if (!parts.has(id)) parts.set(id, { ...part, id });
      if (!failed.parts.includes(part)) listed.add(id);
    }
    for (const asked of asks) {
      const id = ids.get(asked.id) ?? asked.id;
      const there = wanted.get(id);
      if (!there) { wanted.set(id, { ...asked, id }); on.set(id, label); continue; }
      // One part on two boards: as many as on both, with the settings of the first.
      wanted.set(id, { ...there, quantity: there.quantity + asked.quantity, allow_mirror: there.allow_mirror && asked.allow_mirror });
      if (settings(there) !== settings(asked)) {
        const drawing = parts.get(id);
        notes.push(`${drawing ? drawingName(drawing) + ': ' : ''}${id} had other settings on board ${label} than on board ${on.get(id)}. All its copies have those of board ${on.get(id)} now, and are mirrored only if both allowed it.`);
      }
    }
    if (held) {
      const own = renamed(fitting(held, { parts: asks }), new Map(drawn.map((p) => {
        const to = parts.get(ids.get(p.id)!)!;
        return [p.id, { id: to.id, by: [to.bounds_mm[0] - p.bounds_mm[0], to.bounds_mm[1] - p.bounds_mm[1]] as Point }];
      })));
      // Every board has a sheet-0, and its own copy #1 of a part that others have too.
      const name = new Map(own.sheets.map((s, i) => [s.id, `sheet-${stays.sheets.length + i}`]));
      const stock = board === first ? (id: string) => id : stockIn(sheets, request.sheets, own);
      stays.sheets.push(...own.sheets.map((s) => ({ id: name.get(s.id)!, stock_id: stock(s.stock_id) })));
      stays.placements.push(...own.placements.map((p) => ({ ...p, sheet_id: name.get(p.sheet_id)!,
        copy_index: p.copy_index + (copies.get(p.part_id) ?? 0) })));
      cut.push(...(board.cutSheets ?? []).flatMap((id) => name.get(id) ?? []));
    }
    for (const p of asks) { const id = ids.get(p.id) ?? p.id; copies.set(id, (copies.get(id) ?? 0) + p.quantity); }
  }
  // What is said of a drawing comes from the board that has its newest version.
  const newest = new Map<string, Library>();
  for (const l of libraries) for (const { file, newer } of l.imports ?? []) if (!newer || !newest.has(file)) newest.set(file, l);
  const files = [...newest];
  const imports = files.map(([file, l]) => {
    const newer = outdated(libraries).filter((n) => n.file === file).map(({ file: _, ...n }) => n);
    const { newer: _, options: _o, chosen: _c, ...of } = l.imports!.find((i) => i.file === file)!;
    const choices = choicesOfAll(l.imports!.find((i) => i.file === file)!,
      [...libraries.filter((b) => b.parts.some((p) => isFrom(p, file))).flatMap((b) => b.imports?.filter((i) => i.file === file) ?? []),
        // A board that waits for a readable version has its choices apart from the import.
        ...all.filter((b) => b.failed?.parts.some((p) => isFrom(p, file))).map((b) => ({ file, report: l.imports!.find((i) => i.file === file)!.report, options: b.choices?.[file] && asChosen(b.choices[file]) }))]);
    // With parts of two versions, the drawing is neither.
    return newer.length ? { file, report: of.report, newer, ...choices } : { ...of, ...choices };
  });
  const isOf = (file: string, warning: string) => warning.startsWith(`${file}:`);
  // A drawing that failed on one board only is still there from another, with the copies of both.
  const waits = <T extends { id: string }>(all: Iterable<T>, wait = true) => [...all].filter((p) => (parts.has(p.id) && !listed.has(p.id)) === wait);
  return {
    result: null, failed: { parts: waits(parts.values()), asked: waits(wanted.values()) }, ...(stays.placements.length ? holding(stays, cut) : {}),
    library: { ...libraries[0], parts: waits(parts.values(), false), imports,
      warnings: [...notes, ...new Set(libraries.flatMap((l) => l.warnings.filter((w) => !isOfBoard(w) && files.every(([file, of]) => of === l || !isOf(file, w)))))],
      sheet_outlines: files.flatMap(([file, l]) => (l.sheet_outlines ?? []).filter((s) => drawingName(s, l) === file)) },
    request: { ...first.request, sheets, parts: waits(wanted.values(), false) },
  };
}

/** For the sheets that `held` uses, sizes of another board's request `from`: their ids among `sheets`, which get as many
 * more of each as are used up. */
function stockIn(sheets: RequestSheet[], from: RequestSheet[], held: Layout): (id: string) => string {
  const ids = new Map(from.flatMap(({ id: _, ...stock }, i) => {
    const id = stockId(from, i);
    const used = held.sheets.filter((s) => s.stock_id === id).length;
    if (!used) return [];
    const isIt = (s: RequestSheet) => JSON.stringify({ ...s, id: undefined, count: 0 }) === JSON.stringify({ ...stock, count: 0 });
    const at = sheets.findIndex(isIt);
    if (at < 0) sheets.push({ ...stock, count: used });
    else if (sheets[at].count) sheets[at] = { ...sheets[at], count: sheets[at].count + used };
    return [[id, stockId(sheets, at < 0 ? sheets.length - 1 : at)] as const];
  }));
  return (id) => ids.get(id) ?? id;
}
