import { joinBoards, splitBoards } from './boards.js';
import { keptLayout, keysOn, placementKey } from './edit.js';
import { UNTITLED } from './export-names.js';
import type { ImportFailure } from './import-failures.js';
import { startingSheet, withSheetIds } from './sheet-sizes.js';
import { sheetNumber } from './sheets.js';
import type { CheckReport, ImportSelection, Layout, Library, NestRequest, NestResult, PartsList, Project, RequestPart, RequestSheet, SavedBoard, SheetOrigin } from './types.js';

// What a job is, in one place. `BoardState` and `Job` list everything a person's work consists of: Undo and Redo
// (history.ts), switching between boards and saved projects all follow from them. A field added to one of them is part
// of every step at once, and `projectOf` does not compile until the field is saved there or left out by name; what it
// saves, `openJob` has to read. Values are plain data that is replaced, never changed in place: a step refers to them.

/** Said above the sheet sizes: the engine's own words, or an outline in use, which is worded in the shown unit. */
export type SheetMessage = string | { sheet: number; source: string; width_mm: number; height_mm: number };

/** What each board has of its own. A job without boards has one of these. */
export interface BoardState {
  library: Library | null;
  request: NestRequest;
  /** Always a layout for this request and these drawings; `withLayout` sees to it. */
  result: NestResult | null;
  /** The result was changed by hand. */
  edited: boolean;
  /** Placements that stay where they are through the next Nest. */
  locked: ReadonlySet<string>;
  /** Sheets marked as already cut. Their parts are always locked, and Nest adds nothing to them. */
  cut: ReadonlySet<string>;
  /** The locked placements of a layout that was set aside, for the next Nest to build on. */
  kept: Layout | null;
  /** What was chosen for each drawing: its unit, what to cut, what to engrave. */
  choices: Record<string, ImportSelection>;
  /** The layers and colours of the drawings at hand. */
  inventory: NonNullable<Library['imports']>;
  sheetMessages: SheetMessage[];
  /** What the app knows of the sheet sizes beside what the engine asks, by their ids (sheet-sizes.ts). */
  origins: Record<string, SheetOrigin>;
}

/** A board that is not on screen. */
export interface OtherBoard extends BoardState {
  label: string;
  /** Its place among the boards. */
  at: number;
  /** Not opened since the split: it takes over the sheet size and settings of the board before it. */
  fresh?: boolean;
}

export interface Job extends BoardState {
  /** New, Open and the examples start a job with an id of its own. Undo returns to the job before, id and all. */
  id: string;
  name: string;
  /** With parts for several boards: the one on screen, and the others. */
  board: { label: string; at: number } | null;
  boards: OtherBoard[];
  /** The drawings last opened, to import them again with other choices. */
  files: { name: string; text: string }[];
  closeGaps: boolean;
  gapLimit: number;
  /** Drawings of the last import that were left out; they stay in sight until repaired or dismissed. */
  failures: ImportFailure[];
  /** The parts lists that were used, in this order (parts-list.ts). */
  lists: PartsList[];
  /** How many times to make everything, on all boards. Every quantity includes it. */
  sets: number;
  lightburnOutline: boolean;
  seconds: number;
  workers: number;
  seed: number;
  repeatable: boolean;
}

/** A plain rectangle. Every sheet size has an id of its own, which a layout knows it by. */
export const blankSheet = (w = 600, h = 400, m = 5, id = 'sheet-type-1'): RequestSheet => ({
  id, width_mm: w, height_mm: h, count: null, margins_mm: { left: m, right: m, bottom: m, top: m }, defects_mm: [] });

export const emptyRequest = (sheet = blankSheet()): NestRequest => ({ parts: [], sheets: [sheet], spacing_mm: 1, edge_spacing_mm: 1, mode: 'all' });

const NONE: ReadonlySet<string> = new Set();
export const noLayout = { result: null, edited: false, locked: NONE, cut: NONE, kept: null };

/** The layout with what was done to it. */
export const layoutOf = ({ result, edited, locked, cut, kept }: BoardState): Pick<BoardState, keyof typeof noLayout> => (
  { result, edited, locked, cut, kept });

const emptyBoard = (): BoardState => ({ library: null, request: emptyRequest(), ...noLayout, choices: {}, inventory: [], sheetMessages: [], origins: {} });

export const newId = () => `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`;
export const emptyJob = (): Job => ({ id: newId(), name: UNTITLED,
  ...emptyBoard(), ...startingSheet(), board: null, boards: [], files: [], closeGaps: false, gapLimit: 0.05, failures: [], lists: [], sets: 1, lightburnOutline: true,
  seconds: 30, workers: 4, seed: 0, repeatable: false });

export const boardOf = (state: BoardState): BoardState =>
  Object.fromEntries(Object.keys(emptyBoard()).map((key) => [key, state[key as keyof BoardState]])) as unknown as BoardState;

// ---- Saved projects ----

/** Drawings with more text than this, in characters, are not kept with their project: a few of them would take all the
 * room that a browser gives. */
export const MOST_TEXT = 50_000_000;
export const drawingsFit = ({ files }: Job): boolean => files.reduce((n, { text }) => n + text.length, 0) <= MOST_TEXT;

function savedBoard(state: BoardState, withDrawings: boolean): SavedBoard {
  const { library, request, result, edited, locked, cut, kept, choices, inventory, sheetMessages, origins, ...forgotten } = state;
  forgotten satisfies Record<string, never>;
  return { library, request, result,
    ...(locked.size && (result || kept) ? { locked: [...locked] } : {}),
    ...(cut.size && (result || kept) ? { cutSheets: [...cut] } : {}),
    ...(kept && !result ? { kept } : {}), ...(edited ? { edited } : {}),
    ...(Object.keys(choices).length ? { choices } : {}), ...(sheetMessages.length ? { sheetMessages } : {}),
    ...(Object.keys(origins).length ? { origins } : {}),
    // The layers of a drawing can only be chosen while the drawing itself is there.
    ...(withDrawings && inventory.length ? { inventory } : {}) };
}

/** What Save and "Save as a file" write. */
export function projectOf(job: Job): Project {
  const { name, files, closeGaps, gapLimit, failures, lightburnOutline, board, boards, lists, sets,
    // Not saved: how to search, which stays as it is set in the app.
    id, seconds, workers, seed, repeatable, ...state } = job;
  // What is left is the board's. A new field of `Job` has to be named above, to be saved or not.
  ({}) satisfies Record<Exclude<keyof typeof state, keyof BoardState>, never>;
  const withDrawings = drawingsFit(job);
  return { lightburnOutline, version: 1, name, ...savedBoard(state, withDrawings), savedAt: new Date().toISOString(),
    ...(withDrawings && files.length ? { files } : {}), ...(failures.length ? { failures } : {}), ...(closeGaps ? { closeGaps, gapLimit } : {}),
    ...(sets > 1 ? { sets } : {}), ...(lists.length ? { lists } : {}),
    ...(board ? { board: board.label, boards: boards.map(({ label, at, fresh, ...b }) => (
      { label, at, ...(fresh ? { fresh } : {}), ...savedBoard(b, withDrawings) })) } : {}) };
}

const BLANK = emptyBoard();
/** Whether Save would keep the same of both. Which board is on screen makes no difference, and neither does the
 * validator's answer to the same layout. */
export function sameWork(a: Job, b: Job): boolean {
  const work = (job: Job) => {
    const { id, seconds, workers, seed, repeatable, board, ...rest } = job;
    // The one on screen is compared as one of the boards.
    return { ...rest, ...BLANK, boards: boardsOf(job).map(({ result, ...b }) => ({ ...b, layout: result?.layout })) };
  };
  return a === b || same(work(a), work(b));
}

function openedBoard({ library, request, result, locked = [], cutSheets = [], kept, edited = false, choices = {}, inventory = [],
  sheetMessages = [], origins = {}, ...unread }: SavedBoard): BoardState {
  unread satisfies Record<string, never>;
  const layout = result?.layout ?? kept;
  const cut = new Set(layout ? cutSheets : []);
  return { library, request: withSheetIds(request), result, edited, choices, inventory, sheetMessages, origins, kept: (!result && kept) || null, cut,
    locked: new Set(layout ? [...locked, ...keysOn(layout, cut)] : []) };
}

/** Another job in place of `job`: a saved project, or an empty one. Time, Workers, Seed and Repeatable stay as they are set. */
export function openJob(job: Job, project?: Project): Job {
  const { seconds, workers, seed, repeatable } = job;
  const empty = { ...emptyJob(), seconds, workers, seed, repeatable };
  if (!project) return empty;
  const { version, savedAt, name, lightburnOutline = true, board, boards = [], lists = [], sets = 1,
    files = [], failures = [], closeGaps = false, gapLimit = empty.gapLimit, ...saved } = project;
  ({}) satisfies Record<Exclude<keyof typeof saved, keyof SavedBoard>, never>;
  const others = boards.map(({ label, at, fresh, ...b }) => ({ label, at, ...(fresh ? { fresh } : {}), ...openedBoard(b) }));
  return { ...empty, name, files, failures, closeGaps, gapLimit, lightburnOutline, lists, sets, ...openedBoard(saved), boards: others,
    board: board !== undefined && others.length
      ? { label: board, at: [...others.keys(), others.length].find((at) => !others.some((b) => b.at === at)) ?? 0 } : null };
}

// ---- Boards ----

/** Every board in its order, with the one on screen. A job without boards has one, without a label. */
export const boardsOf = (job: Job): OtherBoard[] => (
  [{ ...boardOf(job), ...(job.board ?? { label: '', at: 0 }) }, ...job.boards].sort((a, b) => a.at - b.at));

/** The job with these boards for its own. The one on screen stays there if it is among them, and layouts that the
 * change has made wrong are set aside on the others. */
export function withBoards(job: Job, boards: OtherBoard[]): Job {
  const before = boardsOf(job);
  const all = boards.map((b, at) => {
    const madeFor = b.result && before.find((w) => w.result === b.result);
    return { ...b, at, ...(madeFor && !asksTheSame(madeFor, b) ? aside(b) : {}) };
  });
  const still = all.find((b) => b.label === (job.board?.label ?? ''));
  const shown = still ?? all[0];
  // The layout of the one that was on screen is the history's to set aside, or to bring back (`withLayout`).
  return { ...job, ...boardOf(shown), ...(still ? layoutOf(boards[still.at]) : {}),
    board: all.length > 1 ? { label: shown.label, at: shown.at } : null, boards: all.filter((b) => b !== shown) };
}

/** One board per cut layer, each with the sheets and settings as they are now, and the first on screen. */
export function split(job: Job): Job {
  const [first, ...others] = splitBoards(job.library!, job.request).map(({ label, at, library, request }): OtherBoard => (
    { ...boardOf(job), ...noLayout, sheetMessages: [], label, at, fresh: true, library, request }));
  return { ...job, ...boardOf(first), sheetMessages: job.sheetMessages, board: { label: first.label, at: first.at }, boards: others };
}

export function switchBoard(job: Job, to: OtherBoard): Job {
  const sheet = job.request.sheets[0];
  // What was typed for the first board mostly holds for the next: its size, margin and spacing, but not its defects.
  const request = to.fresh ? { ...job.request, parts: to.request.parts,
    sheets: sheet ? [{ ...blankSheet(sheet.width_mm, sheet.height_mm, sheet.margins_mm.left), ...(sheet.roll ? { roll: true } : {}) }] : to.request.sheets } : to.request;
  const { length } = job.origins[sheet?.id ?? ''] ?? {};
  const origins: BoardState['origins'] = to.fresh && sheet ? { 'sheet-type-1': { start: 'last', ...(length ? { length } : {}) } } : to.origins;
  return { ...job, ...boardOf(to), request, origins, board: { label: to.label, at: to.at },
    boards: [...job.boards.filter((b) => b !== to), { ...boardOf(job), ...job.board! }] };
}

export const join = (job: Job): Job => (
  { ...job, ...noLayout, ...joinBoards({ ...boardOf(job), ...job.board! }, job.boards), board: null, boards: [] });

// ---- The layout ----

/** Equal in content. What is absent equals null, as in the engine; `nothing` can widen that. */
export function same(a: unknown, b: unknown, nothing: (value: unknown) => boolean = (value) => value == null): boolean {
  if (a === b || (nothing(a) && nothing(b)) || (Number.isNaN(a) && Number.isNaN(b))) return true;
  if (typeof a !== 'object' || typeof b !== 'object' || !a || !b) return false;
  if (a instanceof Set || b instanceof Set) return a instanceof Set && b instanceof Set && a.size === b.size && [...a].every((v) => b.has(v));
  if (Array.isArray(a) || Array.isArray(b)) {
    return Array.isArray(a) && Array.isArray(b) && a.length === b.length && a.every((v, i) => same(v, b[i], nothing));
  }
  const [one, other] = [a as Record<string, unknown>, b as Record<string, unknown>];
  return [...new Set([...Object.keys(one), ...Object.keys(other)])].every((key) => same(one[key], other[key], nothing));
}

/** What a part is called is no question of where it lies, and neither is the label that the cut files give it. */
const unnamed = ({ name: _, ...part }: RequestPart) => part;
/** What a sheet is called is no question of what lies on it. */
const unnamedSheets = (request: NestRequest) => ({ ...request, sheets: request.sheets.map(({ name: _, ...sheet }) => sheet) });

/** Whether a layout for `a` is one for `b`: the same drawings for the same request. Ticking a box and clearing it again
 * leaves a `false` where nothing was, which asks for the same. So do the same parts in another order: opening one of
 * several drawings again puts its parts last. */
export function asksTheSame(a: Pick<BoardState, 'library' | 'request'>, b: Pick<BoardState, 'library' | 'request'>): boolean {
  const nothing = (v: unknown) => v == null || v === false || (Array.isArray(v) && !v.length);
  const [{ parts, labels: _, ...rest }, { parts: others, labels: __, ...rest2 }] = [unnamedSheets(a.request), unnamedSheets(b.request)];
  if (parts.length !== others.length || !same(rest, rest2, nothing)) return false;
  const alike = (p: RequestPart, q?: RequestPart) => p === q || (!!q && same(unnamed(p), unnamed(q), nothing));
  if (!parts.every((p, i) => alike(p, others[i].id === p.id ? others[i] : others.find((q) => q.id === p.id)))) return false;
  const [one, other] = [a.library, b.library];
  if (one === other || !one || !other) return one === other;
  const drawn = (library: Library) => {
    const parts = new Map(library.parts.map((p) => [p.id, p]));
    return a.request.parts.map((p) => parts.get(p.id));
  };
  return one.version === other.version && one.tolerance === other.tolerance && same(one.lightburn, other.lightburn) && same(drawn(one), drawn(other));
}

/** What is left of a layout that no longer fits its request: the locked parts, for the next Nest. */
const aside = ({ result, locked, cut }: BoardState) => (
  { ...noLayout, ...(result && locked.size ? { locked, cut, kept: keptLayout(result.layout, locked) } : {}) });

/** Whether `layout` leaves the kept parts where they are, and adds none to a sheet that is cut. */
function holds(layout: Layout, { kept, cut }: Job): boolean {
  const there = new Map(layout.placements.map((p) => [placementKey(p), p]));
  return !kept || (kept.placements.every((p) => same(there.get(placementKey(p)), p))
    && keysOn(layout, cut).length === keysOn(kept, cut).length);
}

/**
 * A layout is made for one request and its drawings. When a change from `from` to `to` asks for something else, the
 * layout is set aside, and its locked parts are kept for the next Nest. When it asks for what an earlier layout of
 * this job was made for, that layout is back with its locks and cut marks. `earlier` is searched in its order.
 */
export function withLayout(from: Job, to: Job, earlier: Job[]): Job {
  if (asksTheSame(from, to)) return to;
  const next: Job = to.result && to.result === from.result ? { ...to, ...aside(to) } : to;
  if (next.result) return next;
  const found = earlier.find((e) => e.result && e.id === next.id && asksTheSame(e, next) && holds(e.result.layout, next));
  return found ? { ...next, result: found.result, edited: found.edited, kept: null,
    locked: new Set([...found.locked, ...next.locked]), cut: new Set([...found.cut, ...next.cut]) } : next;
}

/** The result with another layout. It counts as invalid until the validator has answered. */
export const unchecked = (result: NestResult, layout: Layout): NestResult => ({ ...result, layout,
  validation: { ...result.validation, valid: false, violation_count: 0, violations: [], pending: true } });
/** The job with its layout changed by hand. */
export const withEdit = (job: Job, layout: Layout): Job => (job.result ? { ...job, edited: true, result: unchecked(job.result, layout) } : job);

export const withReport = (result: NestResult, report: CheckReport): NestResult => ({ ...result, validation: report,
  common_line: report.common_line ?? null, lead_in: report.lead_in ?? null, placement_anchor: null, cut_off: report.cut_off });

/** What to say when Undo or Redo took "Already cut" off a sheet that is still there, or null. */
export function marksTakenBack(from: Job, to: Job): string | null {
  const layout = to.result?.layout;
  if (!layout || from.id !== to.id || from.board?.label !== to.board?.label) return null;
  const sheets = layout.sheets.filter(({ id }) => from.cut.has(id) && !to.cut.has(id)).map(({ id }) => id);
  if (!sheets.length) return null;
  const movable = keysOn(layout, new Set(sheets)).some((key) => !to.locked.has(key));
  const numbers = sheets.map((id) => sheetNumber(layout, id));
  return `Sheet${sheets.length > 1 ? 's' : ''} ${numbers.join(', ').replace(/, (\d+)$/, ' and $1')} ${sheets.length > 1 ? 'are' : 'is'} no longer marked as already cut`
    + `${movable ? `, so ${sheets.length > 1 ? 'their' : 'its'} pieces can move again` : ''}.`;
}
