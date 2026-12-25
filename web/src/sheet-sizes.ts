import { keptLayout, placementKey } from './edit.js';
import { blankSheet, emptyRequest, noLayout, unchecked } from './job.js';
import type { BoardState } from './job.js';
import { AS_NEEDED } from './rolls.js';
import type { Layout, NestRequest, Point, Polygon, RequestSheet, SheetOrigin, SheetOutline, SheetPreset } from './types.js';
import { lengthText, toMm, withUnit } from './units.js';
import type { Unit } from './units.js';

// The sheet sizes of a job: what a new one begins with, how others come and go, and the ready-made ones to choose from.
// Each has an id of its own, in the engine's words for a sheet without one. A layout knows its sheets by it, and so does
// `BoardState.origins`, which has what the engine need not know.

const FIRST = 'sheet-type-1';
/** As the engine would call them: the sheets of a project from before they had ids. */
export const withSheetIds = (request: NestRequest): NestRequest => (request.sheets.every((s) => s.id) ? request
  : { ...request, sheets: request.sheets.map((s, i) => (s.id ? s : { ...s, id: `sheet-type-${i + 1}` })) });

/** An id that neither a sheet size has nor a layout of before: that one's sheets are not this size. */
function freeId({ request, result, kept }: BoardState): string {
  const taken = [...request.sheets.map((s) => s.id), ...[result?.layout, kept].flatMap((l) => l?.sheets.map((s) => s.stock_id) ?? [])];
  return `sheet-type-${1 + Math.max(0, ...taken.map((id) => Number(/^sheet-type-(\d+)$/.exec(id ?? '')?.[1] ?? 0)))}`;
}

// ---- What a new job begins with ----

const LAST_KEY = 'nestbolt.lastSheet.v1';
/** The sheet and the spacings of the last search. The height of a roll is all that there is of it. */
export type LastSheet = Pick<RequestSheet, 'width_mm' | 'height_mm' | 'margins_mm' | 'roll'> & Pick<NestRequest, 'spacing_mm' | 'edge_spacing_mm'>;
const asLast = ({ spacing_mm, edge_spacing_mm }: NestRequest, { width_mm, height_mm, margins_mm, roll }: RequestSheet, { length = AS_NEEDED }: SheetOrigin = {}): LastSheet => (
  { width_mm, height_mm: roll ? length : height_mm, margins_mm, spacing_mm, edge_spacing_mm, ...(roll ? { roll } : {}) });
export const plainSheet = () => asLast(emptyRequest(), blankSheet());
const alike = (a: LastSheet, b: LastSheet) => JSON.stringify(a) === JSON.stringify(b);

/** What was used last, unless that was the plain sheet. */
export function lastSheet(): LastSheet | null {
  try {
    const { width_mm, height_mm, margins_mm: { left, right, bottom, top }, spacing_mm, edge_spacing_mm, roll } = JSON.parse(localStorage.getItem(LAST_KEY)!);
    const last = { width_mm, height_mm, margins_mm: { left, right, bottom, top }, spacing_mm, edge_spacing_mm, ...(roll === true ? { roll } : {}) };
    const sound = [left, right, bottom, top, spacing_mm, edge_spacing_mm].every((v) => Number.isFinite(v) && v >= 0)
      && width_mm > left + right && height_mm > bottom + top && Math.max(width_mm, height_mm) <= 100_000;
    return sound && !alike(last, plainSheet()) ? last : null;
  } catch { return null; /* nothing yet, or a browser that stores nothing */ }
}

/** Remembers the first plain sheet of a job that is nested. The sheet of an example is nobody's choice. */
export function rememberSheet({ request, origins }: BoardState) {
  const sheet = request.sheets.find((s) => !s.outline_mm?.length && !s.defects_mm.length && !s.use_first && origins[s.id!]?.start !== 'example');
  try { if (sheet) localStorage.setItem(LAST_KEY, JSON.stringify(asLast(request, sheet, origins[sheet.id!]))); } catch { /* a browser that stores nothing */ }
}

/** The sheet and the spacings of a new job: as used last, or plain ones. */
export function startingSheet(last = lastSheet()): Pick<BoardState, 'request' | 'origins'> {
  if (!last) return { request: emptyRequest(), origins: { [FIRST]: { start: 'plain' } } };
  const { width_mm, height_mm, margins_mm, spacing_mm, edge_spacing_mm, roll } = last;
  const sheet = { ...blankSheet(width_mm, height_mm), margins_mm, ...(roll ? { roll } : {}) };
  return { request: { ...emptyRequest(sheet), spacing_mm, edge_spacing_mm }, origins: { [FIRST]: { start: 'last', ...lengthOf(roll, height_mm) } } };
}

/** How much there is of a sheet that is a roll of this height. */
const lengthOf = (roll: boolean | undefined, height: number): SheetOrigin => (roll && height < AS_NEEDED ? { length: height } : {});

/** What the only sheet size is, while it is the one that the job began with and nobody changed it. */
export const isStart = ({ request: { sheets }, origins, cut }: BoardState): SheetOrigin['start'] => (
  sheets.length === 1 && !cut.size ? origins[sheets[0].id!]?.start : undefined);

/** The sheet is somebody's choice from now on. */
export function chosen(origins: BoardState['origins'], id: string | undefined): BoardState['origins'] {
  if (!id || !origins[id]?.start) return origins;
  const { [id]: { start: _, ...rest }, ...others } = origins;
  return Object.keys(rest).length ? { ...others, [id]: rest } : others;
}

// ---- Adding one ----

/** The board with this sheet size too. It takes the place of the one that the job began with, unless both are wanted. */
export function withSheet<T extends BoardState>(board: T, sheet: RequestSheet, { origin, beside = false }: { origin?: SheetOrigin; beside?: boolean } = {}): T {
  const { request } = board;
  const instead = !beside && !!isStart(board);
  const id = instead ? request.sheets[0].id! : freeId(board);
  const origins = instead ? {} : request.sheets.reduce((all, s) => chosen(all, s.id), board.origins);
  return { ...board, origins: origin ? { ...origins, [id]: origin } : origins,
    request: { ...request, sheets: [...(instead ? [] : request.sheets), { ...sheet, id }] } };
}

// ---- Taking one out ----

/** The pieces on the sheets of this size: those that are cut already, from how many `sheets`, and those that are not. */
export function piecesOf({ result, kept, cut }: BoardState, id: string): { cut: number; sheets: number; toCut: number } {
  const layout = result?.layout ?? kept;
  const theirs = new Set(layout?.sheets.filter((s) => s.stock_id === id).map((s) => s.id));
  const pieces = layout?.placements.filter((p) => theirs.has(p.sheet_id)) ?? [];
  const done = pieces.filter((p) => cut.has(p.sheet_id)).length;
  return { cut: done, sheets: [...theirs].filter((s) => cut.has(s)).length, toCut: pieces.length - done };
}

/**
 * The board without this sheet size. The pieces that are cut from it are made, so they leave with it: that many fewer of
 * their parts are left to nest. The other sheets stay as they are, and with them the layout, unless a piece that is not
 * cut yet lost its place.
 */
export function withoutSheet<T extends BoardState>(board: T, id: string): T {
  const { request, result, kept } = board;
  const { [id]: _, ...origins } = board.origins;
  const sheets = request.sheets.filter((s) => s.id !== id);
  const layout = result?.layout ?? kept;
  if (!layout) return { ...board, origins, request: { ...request, sheets } };
  const gone = new Set(layout.sheets.filter((s) => s.stock_id === id).map((s) => s.id));
  const made = new Map<string, number>();
  for (const p of layout.placements) if (gone.has(p.sheet_id) && board.cut.has(p.sheet_id)) made.set(p.part_id, (made.get(p.part_id) ?? 0) + 1);
  const parts = request.parts.map((p) => (made.has(p.id) ? { ...p, quantity: Math.max(0, p.quantity - made.get(p.id)!) } : p));
  // The copies that stay are counted from 0 again, as there are fewer of them; the locks keep to theirs.
  const counted = new Map<string, number>();
  const keys = new Map<string, string>();
  const placements = layout.placements.filter((p) => !gone.has(p.sheet_id)).map((p) => {
    const n = counted.get(p.part_id) ?? 0;
    counted.set(p.part_id, n + 1);
    const now = made.has(p.part_id) ? { ...p, copy_index: n } : p;
    keys.set(placementKey(p), placementKey(now));
    return now;
  });
  const rest: Layout = { ...layout, sheets: layout.sheets.filter((s) => !gone.has(s.id)), placements };
  const locked = new Set([...board.locked].flatMap((key) => keys.get(key) ?? []));
  const cut = new Set([...board.cut].filter((s) => !gone.has(s)));
  // A later sheet can have the id of one that is gone, and what was left of that one is no rest of it.
  for (const [k, { rest: of, ...origin }] of Object.entries(origins)) if (of && gone.has(of)) origins[k] = origin;
  const next = { ...board, origins, request: { ...request, parts, sheets }, locked, cut };
  if (result && placements.length && !piecesOf(board, id).toCut) return { ...next, result: unchecked(result, rest) };
  const still = keptLayout(rest, locked);
  return { ...next, ...noLayout, ...(still.placements.length ? { locked, cut, kept: still } : {}) };
}

const withOne = <T extends BoardState>(board: T, id: string, to: (sheet: RequestSheet) => RequestSheet): T => (
  { ...board, request: { ...board.request, sheets: board.request.sheets.map((s) => (s.id === id ? to(s) : s)) } });

// ---- Rolls ----

/** The sheet size as the roll that it is: its width is the short side, and there is as much of it as the long one says. */
export function asRoll<T extends BoardState>(board: T, id: string): T {
  const { width_mm: w, height_mm: h } = board.request.sheets.find((s) => s.id === id)!;
  const { flat: _, ...origin } = chosen(board.origins, id)[id] ?? {};
  return withOne({ ...board, origins: { ...board.origins, [id]: { ...origin, ...lengthOf(true, Math.max(w, h)) } } }, id,
    (s) => ({ ...s, width_mm: Math.min(w, h), height_mm: Math.max(w, h), roll: true }));
}

/** How much there is of a roll as it was typed; undefined is as much as the parts need. A layout that needs less of it stays. */
export function withLength<T extends BoardState>(board: T, id: string, length: number | undefined): T {
  const { length: _, ...origin } = chosen(board.origins, id)[id] ?? {};
  const next = { ...board, origins: { ...board.origins, [id]: { ...origin, ...(length === undefined ? {} : { length }) } } };
  const most = board.result || board.kept ? board.request.sheets.find((s) => s.id === id)!.height_mm : AS_NEEDED;
  return withOne(next, id, (s) => ({ ...s, height_mm: Math.min(most, length ?? AS_NEEDED), ...(length === undefined ? { count: null, use_first: undefined } : {}) }));
}

// ---- Leftovers: a sheet size with a shape of its own ----

/** What an outline from a drawing says of a sheet. */
export const shapeOf = ({ width_mm, height_mm, outline_mm, tolerance_mm }: SheetOutline): Partial<RequestSheet> => (
  { width_mm, height_mm, outline_mm, outline_tolerance_mm: tolerance_mm });

/** Gives a sheet size the shape of a leftover. There is one of it, to use up first, unless somebody said otherwise: since
 * `asked` as well, while its file was read. */
export function withShape<T extends BoardState>(board: T, id: string, shape: Partial<RequestSheet>, origin: SheetOrigin, asked?: RequestSheet): T {
  return withOne({ ...board, origins: { ...board.origins, [id]: origin } }, id, (s) => ({ ...s, from_import: undefined, roll: undefined, ...shape, count: s.count ?? 1,
    use_first: s.outline_mm?.length || (asked && s.use_first !== asked.use_first) ? s.use_first : true }));
}

/** Everything that is drawn of a sheet, this many times as large. */
export function scaled(sheet: RequestSheet, times: number): RequestSheet {
  const ring = (points: Point[]) => points.map(([x, y]): Point => [x * times, y * times]);
  const all = (polygons: Polygon[] = []) => polygons.map(({ outer, holes }) => ({ outer: ring(outer), holes: holes.map(ring) }));
  return { ...sheet, width_mm: sheet.width_mm * times, height_mm: sheet.height_mm * times, outline_mm: all(sheet.outline_mm), defects_mm: all(sheet.defects_mm),
    outline_tolerance_mm: (sheet.outline_tolerance_mm ?? 0) * times };
}

/** The width or the height as it was typed. What has a shape of its own grows with it, bad spots and all. */
export function withSide<T extends BoardState>(board: T, id: string, side: 'width_mm' | 'height_mm', mm: number): T {
  const { guess: _, ...origin } = board.origins[id] ?? {};
  const origins = board.origins[id]?.guess ? { ...board.origins, [id]: origin } : chosen(board.origins, id);
  return withOne({ ...board, origins }, id, (s) => ({ ...(s.outline_mm?.length ? scaled(s, mm / s[side]) : s), [side]: mm }));
}

/** An answer to a question about a leftover: the question goes, and `to` is what changes. */
export function answered<T extends BoardState>(board: T, id: string, question: 'guess' | 'marks' | 'others', to: (sheet: RequestSheet) => RequestSheet = (s) => s): T {
  const { [question]: _, ...origin } = board.origins[id] ?? {};
  return withOne({ ...board, origins: { ...board.origins, [id]: origin } }, id, to);
}

/** The bad spots of a sheet: those that its outline has, and those that were typed. */
export const spotsIn = ({ outline_mm = [], defects_mm }: Pick<RequestSheet, 'outline_mm' | 'defects_mm'>) => (
  outline_mm.reduce((n, p) => n + p.holes.length, defects_mm.length));
export const spotsText = (n: number) => `${n} bad spot${n === 1 ? '' : 's'}`;

// ---- The ready-made sizes ----

/** The label is what a size is called in the list, and its name there. */
type Ready = Pick<SheetPreset, 'label' | 'w' | 'h' | 'roll'>;
const METRIC: Ready[] = [
  { label: 'Diode laser 300×200', w: 300, h: 200 },
  { label: 'Glowforge / 12×12 in (304.8×304.8)', w: 304.8, h: 304.8 },
  { label: 'CO2 bed 600×400', w: 600, h: 400 },
  { label: 'Plywood 1220×2440', w: 1220, h: 2440 },
  { label: 'Sheet metal 1250×2500', w: 1250, h: 2500 },
  { label: 'Sheet metal 1500×3000', w: 1500, h: 3000 },
  { label: 'Fabric roll 1500 mm wide', w: 1500, h: AS_NEEDED, roll: true },
];
/** What is sold where people measure in inches. */
const INCHES: Ready[] = [...([
  ['Glowforge 12×12 in', 12, 12], ['Glowforge 12×20 in', 12, 20], ['Laser sheet 12×24 in', 12, 24],
  ['Plywood 24×48 in', 24, 48], ['Plywood 48×96 in (4×8 ft)', 48, 96], ['Baltic birch 60×60 in (5×5 ft)', 60, 60],
  ['Sheet metal 48×120 in (4×10 ft)', 48, 120], ['Sheet metal 60×120 in (5×10 ft)', 60, 120],
] as const).map(([label, w, h]) => ({ label, w: toMm(w, 'in'), h: toMm(h, 'in') })), { label: 'Fabric roll 60 in wide', w: toMm(60, 'in'), h: AS_NEEDED, roll: true }];
export const readySizes = (unit: Unit) => (unit === 'in' ? INCHES : METRIC);

/** The sheet that a ready-made or kept size stands for. */
export const sheetFrom = ({ w, h, roll }: Ready, margin?: number): { sheet: RequestSheet; origin?: SheetOrigin } => (
  { sheet: { ...blankSheet(w, h, margin), ...(roll ? { roll } : {}) }, ...(roll && h < AS_NEEDED ? { origin: lengthOf(roll, h) } : {}) });

const rollText = (width: number, height: number, unit: Unit) => `roll ${withUnit(width, unit)} wide${height < AS_NEEDED ? `, ${withUnit(height, unit)} long` : ''}`;
/** What a sheet that the browser keeps is called in the list. In millimetres that is also its name there. */
export function savedText(preset: SheetPreset, unit: Unit) {
  const { w, h, margin, roll } = preset;
  if (roll) return `Saved ${rollText(w, h, unit)} (m${lengthText(margin, unit)})`;
  return unit === 'mm' ? preset.label : `Saved ${lengthText(w, unit)}×${lengthText(h, unit)} in (m${lengthText(margin, unit)})`;
}

/** "2440 × 1220 mm, margin 5, spacing 6" */
export const lastText = ({ width_mm, height_mm, margins_mm, spacing_mm, roll }: LastSheet, unit: Unit, spacing: boolean) => (
  `${roll ? rollText(width_mm, height_mm, unit) : `${lengthText(width_mm, unit)} × ${withUnit(height_mm, unit)}`}, margin ${lengthText(margins_mm.left, unit)}${spacing ? `, spacing ${lengthText(spacing_mm, unit)}` : ''}`);
