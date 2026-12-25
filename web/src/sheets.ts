import type { BoardState } from './job.js';
import type { Layout, NestRequest, RequestSheet } from './types.js';

// What the page says of a sheet of the layout: its number, its size, and which sheet size or leftover it is.

/** A sheet's number is its place in the layout, from 1: in headings, in the names of files and on the job sheet. */
export const sheetNumber = (layout: Layout, id: string) => layout.sheets.findIndex((s) => s.id === id) + 1;

const counted = (id: string) => Number(/(\d+)$/.exec(id)?.[1] ?? NaN);

/** The number that a sheet of a layout had when the layout was set aside: other sheets have gone from it since. */
export const keptNumber = (layout: Layout, id: string) => (Number.isNaN(counted(id)) ? sheetNumber(layout, id) : counted(id) + 1);

/** The number of a sheet of the job: of its layout or, while a change has set that aside, of what is kept of it. */
export const numberIn = ({ result, kept }: Pick<BoardState, 'result' | 'kept'>, id: string) => (
  result ? sheetNumber(result.layout, id) : kept ? keptNumber(kept, id) : 0);

/** The sheets in the order of their ids. The engine puts the sheets with locked parts first, and a sheet that is
 * already cut must not get another number for that. */
export function inOrder(layout: Layout): Layout {
  const sheets = [...layout.sheets].sort((a, b) => counted(a.id) - counted(b.id) || 0);
  return sheets.every((s, i) => s === layout.sheets[i]) ? layout : { ...layout, sheets };
}

/** Which of the request's sheet sizes a sheet is, from 0: the engine calls one `sheet-type-1` if it has no id. */
export function sizeOf(request: NestRequest, layout: Layout, sheet: string): number {
  const stock = layout.sheets.find((s) => s.id === sheet)?.stock_id;
  const own = request.sheets.findIndex((s) => s.id === stock);
  const at = own >= 0 ? own : Number(stock?.replace('sheet-type-', '')) - 1;
  return request.sheets[at] ? at : 0;
}

/** The size that a sheet was taken from. */
export const stockOf = (request: NestRequest, layout: Layout, sheet: string): RequestSheet => request.sheets[sizeOf(request, layout, sheet)];

/** Which sheet to fetch, where it is no plain sheet of the only size: "leftover “Door panel”", "off the roll", "sheet size 2". */
export function kindOf(request: NestRequest, layout: Layout, sheet: string): string | null {
  const at = sizeOf(request, layout, sheet);
  const { name, roll, use_first, outline_mm } = request.sheets[at];
  const leftover = use_first || outline_mm?.length;
  const called = name?.trim();
  if (called) return `${leftover && !/leftover/i.test(called) ? 'leftover ' : ''}“${called}”`;
  if (roll) return 'off the roll';
  if (leftover) return 'leftover';
  return request.sheets.length > 1 ? `sheet size ${at + 1}` : null;
}

/** The sheets as they are shown: those that are still to be cut, then those that are done. */
export const toCutFirst = (layout: Layout, cut: ReadonlySet<string>) => (
  cut.size ? [...layout.sheets.filter((s) => !cut.has(s.id)), ...layout.sheets.filter((s) => cut.has(s.id))] : layout.sheets);

/** Which way the grain runs on a sheet, if a part of the job may only lie along it or across it: along the longer side,
 * and along a roll however little of it is used, as the check of turned sheets supposes too (fit.ts). */
export function grainOf({ parts }: NestRequest, { width_mm, height_mm, roll }: RequestSheet): 'level' | 'upright' | null {
  const follows = parts.some(({ quantity, rotations: r }) => quantity > 0 && r.kind === 'list' && r.degrees.length > 0
    && r.degrees.every((d) => (d - r.degrees[0]) % 180 === 0));
  if (!follows) return null;
  return roll || width_mm < height_mm ? 'upright' : width_mm > height_mm ? 'level' : null;
}
