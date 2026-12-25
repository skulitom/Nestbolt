import { layerOf } from './boards.js';
import type { ImportFailure } from './import-failures.js';
import { boardOf, boardsOf, withBoards } from './job.js';
import type { BoardState, Job, OtherBoard } from './job.js';
import { quantitiesInNames } from './parts-list.js';
import type { Library, LibraryPart, RequestPart } from './types.js';

// What reading drawings makes of the job. A drawing belongs to the whole job, not to the board on screen: it is read
// once, and each board that has it gets what was read, with the quantities and rotations that it had there.

/** The row of a part that is new in the parts table. */
export const newRow = (id: string, quantity: number): RequestPart => (
  { id, quantity, rotations: { kind: 'list', degrees: [0, 90, 180, 270] }, allow_mirror: false, priority: 1 });

const from = (file: string) => ({ source }: { source: string }) => source.startsWith(`${file}#`);

/** The rows that a drawing has in the parts table of each board, by the board's label. Of a drawing that did not open the
 * last time, those that it had before. */
export function rowsOf(job: Job, file: string): Record<string, RequestPart[]> {
  const rows = boardsOf(job).map(({ label, library, request }) => {
    const theirs = new Set(library?.parts.filter(from(file)).map((p) => p.id));
    return [label, request.parts.filter((p) => theirs.has(p.id))] as const;
  }).filter(([, parts]) => parts.length);
  return rows.length ? Object.fromEntries(rows) : job.failures.find((f) => f.file === file)?.had ?? {};
}

/** The ids of all those rows. */
export const rowIds = (job: Job): Set<string> => new Set([...boardsOf(job).flatMap((b) => b.request.parts),
  ...job.failures.flatMap((f) => Object.values(f.had ?? {}).flat())].map((p) => p.id));

/** `next` where the first of the `old` ones was, or at the end. */
function instead<T>(items: T[] | undefined = [], old: (item: T) => boolean, next: T[] = []): T[] {
  const at = items.findIndex(old);
  const rest = items.filter((item) => !old(item));
  return at < 0 ? [...rest, ...next] : [...rest.slice(0, at), ...next, ...rest.slice(at)];
}

/** Every board with a drawing as it was read now, or without it where `read` is null. */
function reread(job: Job, boards: OtherBoard[], file: string, read: Library | null, opened: boolean): OtherBoard[] {
  const theirs = from(file);
  const rows = rowsOf(job, file);
  const reported = (b: OtherBoard) => !!b.library?.imports?.some((r) => r.file === file);
  const having = boards.filter((b) => rows[b.label]);
  /** Its parts on each of these boards, with those that were taken out of the table. */
  const drawn = new Map(having.map((b) => [b, b.library?.parts.filter(theirs) ?? []]));
  const had = (b: OtherBoard, id: string) => rows[b.label].some((p) => p.id === id) || drawn.get(b)!.some((p) => p.id === id);
  // Boards that were made from the layers of the drawings go on following them.
  const layered = having.length > 0 && having.every((b) => drawn.get(b)!.every((p) => layerOf(p) === b.label));
  const all = having.flatMap((b) => [...rows[b.label], ...drawn.get(b)!]).map((p) => p.id).filter((id) => !id.endsWith('-mirrored'));
  // A part that is new in it goes where all the others were, or else on one board: on the one on screen if it can.
  const whole = having.filter((b) => all.every((id) => had(b, id)));
  const shown = (b: OtherBoard) => b.label === (job.board?.label ?? '');
  const rest = whole.length ? whole : [having.find(shown) ?? having[0] ?? boards.find(shown)!];
  const homes = (part: LibraryPart): OtherBoard[] => {
    const layer = layered && boards.find((b) => b.label === layerOf(part));
    if (layer) return [layer];
    const known = having.filter((b) => had(b, part.id));
    return known.length ? known : rest;
  };
  // Reading it again for another choice brings nothing back that was taken out of all tables; opening it does.
  const parts = read && (opened || having.length || !boards.some(reported)) ? read.parts.map((part) => ({ part, on: homes(part) })) : [];
  const row = (b: OtherBoard, part: LibraryPart): RequestPart => {
    const known = [...rows[b.label] ?? [], ...Object.values(rows).flat()].find((p) => p.id === part.id);
    // Engraving cannot be mirrored.
    return known ? { ...known, allow_mirror: known.allow_mirror && !part.artwork?.elements?.length } : newRow(part.id, job.sets);
  };
  return boards.map((b) => {
    const { library, request } = b;
    // A LightBurn project is the whole job, and is not mixed with drawings.
    if (library?.lightburn) return library.lightburn.file === file ? { ...b, library: null, request: { ...request, parts: [] } } : b;
    const next = parts.filter(({ on }) => on.includes(b)).map(({ part }) => part);
    if (!next.length && !reported(b) && !library?.parts.some(theirs)) return b;
    const old = new Set(rows[b.label]?.map((p) => p.id));
    return { ...b,
      library: { version: 1, ...library, tolerance: read?.tolerance ?? library!.tolerance,
        parts: instead(library?.parts, theirs, next),
        sheet_outlines: instead(library?.sheet_outlines, theirs, read?.sheet_outlines),
        warnings: instead(library?.warnings, (w) => w.startsWith(`${file}:`), read?.warnings),
        imports: instead(library?.imports, (r) => r.file === file, read?.imports) },
      request: { ...request, parts: instead(request.parts, (p) => old.has(p.id), next.map((part) => row(b, part))) } };
  });
}

/**
 * The job with drawings that were read: a library for each file that opened, and the others, whose parts must not be
 * nested. A drawing that some boards have already is replaced on these, and one that none has goes on the board on screen.
 * `opened` says that a person opened them now; otherwise they are read again for other choices. Files that failed before
 * stay listed then, and those that parts wait for always do, until they open or are left out.
 */
export function withDrawings(job: Job, read: Library[], failed: ImportFailure[], opened: boolean): Job {
  const files = new Map<string, Library | null>([...read.map((r) => [r.imports![0].file, r] as const), ...failed.map((f) => [f.file, null] as const)]);
  const boards = [...files].reduce((all, [file, library]) => reread(job, all, file, library, opened), boardsOf(job));
  const lost = failed.map((f): ImportFailure => { const had = rowsOf(job, f.file); return Object.keys(had).length ? { ...f, had } : f; });
  const before = job.failures.filter((f) => !files.has(f.file) && (!opened || f.had));
  return { ...withBoards(job, boards), failures: [...before, ...lost] };
}

/** The job without what these files gave it. */
export const withoutFiles = (job: Job, files: string[]): Job => (
  withBoards(job, files.reduce((all, file) => reread(job, all, file, null, true), boardsOf(job))));

/** What is chosen for the drawings, and the layers there are to choose from, are the same on every board. */
export const onEveryBoard = (job: Job, part: Partial<Pick<BoardState, 'choices' | 'inventory'>>): Job => (
  { ...job, ...part, boards: job.boards.map((b) => ({ ...b, ...part })) });

/** As many of each part as the name of its file asks for, on every board where nobody has said otherwise. */
export const asNamed = (job: Job): Job => withBoards(job, boardsOf(job).map((b) => {
  const asked = new Map(quantitiesInNames({ ...job, ...boardOf(b) }).flatMap(({ quantity, ids }) => ids.map((id) => [id, quantity * job.sets] as const)));
  return asked.size ? { ...b, request: { ...b.request, parts: b.request.parts.map((p) => ({ ...p, quantity: asked.get(p.id) ?? p.quantity })) } } : b;
}));
