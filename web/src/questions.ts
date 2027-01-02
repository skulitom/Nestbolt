// What the app asks about a drawing that is open, and what it takes to answer after another one was opened.
import { fingerprint } from './boards.js';
import { drawingName } from './part-source.js';
import type { Board, Library, LibraryPart, RequestPart } from './types.js';

/** A drawing as it was read. */
export interface Drawing { name: string; text: string }

/** The drawings of each import, the last one's at the end: an answer imports its drawing again, whatever was opened since.
 * `files` are those read now of the `list` that was opened, or nothing when none could be: then no version of them is left.
 * A drawing that is open nowhere any more goes. */
export function withOpened(batches: Drawing[][], list: { name: string }[], files: Drawing[] | null, isOpen: (file: string) => boolean): Drawing[][] {
  const opened = new Set(list.map((f) => f.name));
  const others = batches.map((batch) => batch.filter((f) => !opened.has(f.name) && (!files || isOpen(f.name))));
  return files ? [...others.filter((batch) => batch.length), files] : others;
}

/** One version of a drawing, whatever unit it was read in. */
const version = (print: string) => print.slice(0, print.lastIndexOf('-'));
/** Whether `drawing` is the version that an import is from: another board may have opened a newer one. */
export const isVersion = (drawing: Drawing, print?: string) => !!print && version(print) === version(fingerprint(drawing.text));
/** Names an answer that changes nothing in the parts, such as “cut it out”. It holds for this version of the drawing, and for
 * the board that it was given on. */
export const answerTo = (question: 'holes' | 'colours' | 'layers', { file, drawing }: { file: string; drawing?: string }, board = '') =>
  `${question} ${drawing ? version(drawing) : file} ${board}`.trim();

/** Which drawings a board asks about: not one whose parts were taken off its list, nor one that only other boards have parts of. */
export function asksAbout(library: Library | null, parts: RequestPart[], boards: Board[]): (file: string) => boolean {
  const ids = new Set(parts.map((p) => p.id)), here = new Set<string>(), listed = new Set<string>();
  for (const part of library?.parts ?? []) {
    const file = drawingName(part);
    here.add(file);
    if (ids.has(part.id)) listed.add(file);
  }
  const elsewhere = new Set(boards.flatMap((b) => (b.library?.parts ?? []).map((p) => drawingName(p))));
  return (file) => listed.has(file) || (!here.has(file) && !elsewhere.has(file));
}

/** Puts what was read again, `next`, in the place of what it replaces in `all`, so that an answer moves nothing in the list. */
export function inPlace<T>(all: T[], next: T[], isReadAgain: (file: string) => boolean, fileOf: (item: T) => string): T[] {
  const left = new Set(next.map(fileOf));
  const list = all.flatMap((item) => {
    const file = fileOf(item);
    return !isReadAgain(file) ? [item] : left.delete(file) ? next.filter((n) => fileOf(n) === file) : [];
  });
  return [...list, ...next.filter((n) => left.has(fileOf(n)))];
}

/** Whether a part that an answer took off the list lies on one of its drawing's parts now: marking that is kept, and what
 * was cut out inside it. */
export const isOnPart = ({ bounds_mm: [x0, y0, x1, y1], ...part }: LibraryPart, parts: LibraryPart[]): boolean => parts.some((p) =>
  drawingName(p) === drawingName(part) && p.bounds_mm[0] <= x0 && p.bounds_mm[1] <= y0 && p.bounds_mm[2] >= x1 && p.bounds_mm[3] >= y1);

/** Whether an import message says only that the drawing's marks are in every file: nothing is left out of one. */
export const isRoutine = (warning: string) =>
  /: \d+ drawing element\(s\) on \d+ part\(s\) move with their part in SVG exports, \d+ of them on engraving layers in DXF exports too(; their text is drawn as plain single lines, not in its font)?$/.test(warning);
