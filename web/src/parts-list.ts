import { boardOf, boardsOf, noLayout, withBoards } from './job.js';
import type { Job, OtherBoard } from './job.js';
import type { Library, ListReport, ListedPart, PartsList, RequestPart, RequestSheet, Rotations } from './types.js';

// What a parts list makes of the job: its parts, their quantities and their boards. The engine reads the list
// (crates/core/src/project/list.rs); here its answer meets what the person has done in the meantime.

/** The list that is typed in the app. The engine tells lists from drawings by their ending. */
export const TYPED = 'typed.txt';
const PASTED = /^pasted( \d+)?\.txt$/;
/** A name for rows that were pasted on the page. */
export const freeName = (taken: string[]) => ['pasted.txt', ...taken.map((_, i) => `pasted ${i + 2}.txt`)].find((name) => !taken.includes(name))!;
export const listTitle = (name: string) => (name === TYPED ? 'Typed sizes' : PASTED.test(name) ? `Pasted rows${PASTED.exec(name)![1] ?? ''}` : name);
/** As `is_list` in the core. Of some of these, the engine says what to save them as. */
export const isListFile = (file: string) => /\.(csv|tsv|txt|xlsx|xlsm|xlsb|xls|ods|numbers)$/i.test(file);
/** A workbook can have a list on each of its sheets, so each has a name of its own. */
export const listName = (file: string, sheet: string | null, sheets: string[]) => (
  sheet && sheets.length > 1 ? file.replace(/(\.[^.]*)?$/, (ending) => ` (${sheet})${ending}`) : file).replace(/#/g, ' ');

/** How the engine read a list, and a library of the rectangles and discs for its rows with a size. */
export interface ListReading { report: ListReport; library: Library }

/** The drawings of all boards: a list speaks of the whole job. */
export function everyPart(job: Job): Library | null {
  const libraries = boardsOf(job).flatMap((b) => b.library ?? []);
  return libraries.length ? { ...libraries[0], sheet_outlines: libraries.flatMap((l) => l.sheet_outlines ?? []),
    parts: [...new Map(libraries.flatMap((l) => l.parts).map((p) => [p.id, p])).values()] } : null;
}

const ANY: Rotations = { kind: 'list', degrees: [0, 90, 180, 270] };
/** As the core has it: the grain of a sheet runs along its longer side. */
const along = (grain: ListedPart['grain'], sheet?: RequestSheet): Rotations => (!grain ? ANY
  : { kind: 'list', degrees: (grain === 'width') === (!!sheet && sheet.height_mm > sheet.width_mm) ? [0, 180] : [90, 270] });

/** What `next` holds, in the order of `before`; what is new comes last. */
function inPlace<T extends { id: string }>(before: { id: string }[], next: T[]): T[] {
  const by = new Map(next.map((n) => [n.id, n]));
  const old = before.flatMap(({ id }) => by.get(id) ?? []);
  return [...new Set([...old, ...next])];
}

const key = (board: string, id: string) => `${board}\n${id}`;
const idIn = (key: string) => key.slice(key.indexOf('\n') + 1);
const board = ({ label }: { label: string }) => label || 'No material';
/** The parts that a list asked for when it was last used. */
export const askedFor = ({ asked = {} }: PartsList): Set<string> => new Set(Object.keys(asked).filter((k) => asked[k] > 0).map(idIn));

/**
 * The job with what a list asks for: the quantities of the drawings it names, and a part for each row with a size.
 * Parts of several materials go on boards of their own. Drawings that the list leaves out get the quantity 0, or with
 * `others` stay as they are. A list that is used again changes only what was changed in it.
 */
export function withList(job: Job, { name, text, unit_mm }: PartsList, { report, library }: ListReading, others = false): Job {
  let before = boardsOf(job);
  // The one board there was becomes the first of several, or the last, for the drawings that are on none of them.
  const several = report.boards.length > 0 && !before[0].label;
  if (several) before = [{ ...before[0], label: others ? 'Not on the list' : board(report.boards[0]) }];
  const asked = job.lists.find((l) => l.name === name)?.asked ?? {};
  const now: Record<string, number> = {};
  const rows = new Map(before.flatMap((b) => b.request.parts).map((p) => [p.id, p]));
  const drawings = new Map(before.flatMap((b) => b.library?.parts ?? []).filter((p) => !p.source.startsWith(`${name}#`)).map((p) => [p.id, p]));
  const parts = new Map([...library.parts.map((p) => [p.id, p] as const), ...drawings]);
  // Without materials, a list stays on the board where it was used before, whichever is on screen.
  const home = before.find((b) => Object.keys(asked).some((k) => k.startsWith(key(b.label, '')))) ?? { label: job.board?.label ?? '' };
  const groups = new Map(report.boards.length ? report.boards.map((b) => [board(b), b.parts] as const)
    : [[home.label, report.parts.filter((p) => !report.beside.includes(p.id))] as const]);
  const listed = new Set([...groups.values()].flat().map((p) => p.id));

  const row = (b: OtherBoard, { id, quantity, grain }: ListedPart): RequestPart => {
    const at = key(b.label, id);
    now[at] = quantity;
    const known = rows.get(id);
    // What it was, here or on the one board from which it moves.
    const were = Object.keys(asked).filter((k) => idIn(k) === id);
    const was = at in asked ? { asked: asked[at], row: b.request.parts.find((p) => p.id === id) }
      : { asked: were.length === 1 ? asked[were[0]] : undefined, row: known };
    return { id, allow_mirror: false, priority: 1, ...known,
      rotations: known && (!grain || were.length) ? known.rotations : along(grain, b.request.sheets[0]),
      quantity: was.row && was.asked === quantity ? was.row.quantity : quantity * job.sets };
  };
  const put = (b: OtherBoard): OtherBoard => {
    const wanted = groups.get(b.label) ?? [];
    const stays = ({ id }: { id: string }) => drawings.has(id) && !listed.has(id);
    const rest = b.request.parts.filter(stays).map((p) => (!report.unlisted.includes(p.id) ? p
      : others ? { ...p, quantity: p.quantity || job.sets } : row(b, { id: p.id, quantity: 0 })));
    const drawn = b.library?.parts ?? [];
    const next = inPlace(drawn, [...drawn.filter(stays), ...wanted.flatMap((p) => parts.get(p.id) ?? [])]);
    return { ...b,
      library: next.length ? { ...(b.library ?? library), parts: next } : null,
      request: { ...b.request, parts: inPlace(b.request.parts, [...rest, ...wanted.map((p) => row(b, p))]) } };
  };
  const blank = (label: string): OtherBoard => ({ ...boardOf(job), ...noLayout, sheetMessages: [], label, at: 0, fresh: true,
    library: job.library && { ...job.library, parts: [] }, request: { ...job.request, parts: [] } });
  const more = [...groups.keys()].filter((label) => !before.some((b) => b.label === label)).map(blank);
  const boards = (several && others ? [...more, ...before] : [...before, ...more]).map(put);
  const full = boards.filter((b) => b.request.parts.length);
  const used: PartsList = { name, text, unit_mm, asked: now, ...(report.problems.length ? { unusable: report.problems.length } : {}) };
  return withBoards({ ...job, lists: job.lists.some((l) => l.name === name) ? job.lists.map((l) => (l.name === name ? used : l)) : [...job.lists, used] },
    full.length ? full : boards.slice(0, 1));
}

/** The job without a list and the rectangles and discs it gave. Quantities of drawings stay, and those that it left
 * out are cut again. */
export function withoutList(job: Job, name: string): Job {
  const list = job.lists.find((l) => l.name === name);
  if (!list) return job;
  const back = (label: string, p: RequestPart) => (p.quantity || list.asked?.[key(label, p.id)] !== 0 ? p : { ...p, quantity: job.sets });
  const nothing: ListReport = { columns: '', parts: [], boards: [], added: [], problems: [], beside: [], unlisted: [], notes: [] };
  const next = withList(job, list, { report: nothing, library: { ...(job.library ?? { version: 1, tolerance: 0, warnings: [] }), parts: [] } });
  return withBoards({ ...next, lists: next.lists.filter((l) => l.name !== name) }, boardsOf(next).map((b) => (
    { ...b, request: { ...b.request, parts: b.request.parts.map((p) => back(b.label, p)) } })));
}

/** Everything `sets` times instead of as often as before. Copies beyond whole sets, such as two spare feet, stay as many. */
export function withSets(job: Job, sets: number): Job {
  const times = (n: number) => Math.floor(n / job.sets) * sets + n % job.sets;
  return withBoards({ ...job, sets }, boardsOf(job).map((b) => ({ ...b,
    request: { ...b.request, parts: b.request.parts.map((p) => ({ ...p, quantity: times(p.quantity) })) } })));
}

/** The most sets there can be: a job takes 10,000 copies of a part. */
export const mostSets = (job: Job): number => Math.max(job.sets, Math.floor(10_000
  / Math.max(1, ...boardsOf(job).flatMap((b) => b.request.parts.map((p) => Math.floor(p.quantity / job.sets))))));

/** Drawings whose file name says how many to cut, where the table still has one for each set and no list says otherwise. */
export function quantitiesInNames(job: Job): { file: string; quantity: number; ids: string[] }[] {
  const listed = new Set(job.lists.flatMap((l) => Object.keys(l.asked ?? {})).map(idIn));
  const sources = new Map((job.library?.parts ?? []).map((p) => [p.id, p.source]));
  return (job.library?.imports ?? []).flatMap(({ file, quantity_in_name: quantity = 1 }) => {
    if (quantity === 1 || job.choices[file]?.ignoreQuantity || !job.files.some((f) => f.name === file)) return [];
    const ids = job.request.parts.filter((p) => p.quantity === job.sets && !listed.has(p.id) && sources.get(p.id)?.startsWith(`${file}#`)).map((p) => p.id);
    return ids.length ? [{ file, quantity, ids }] : [];
  });
}
