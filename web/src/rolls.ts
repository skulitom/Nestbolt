import { layoutBounds } from './preview-geometry.js';
import type { BoardState } from './job.js';
import type { CutOff, Layout, Library, NestRequest, RequestSheet } from './types.js';
import { fromMm, withUnit } from './units.js';
import type { Unit } from './units.js';

// A roll is as long as the parts need. In the request its `height_mm` is what the layout needs of it, so that every
// picture and file is of the piece that is cut off; `SheetOrigin.length` is how much there is of it, if somebody said so.

/** How much of a roll the engine lays out at once when nobody says how much there is (crates/core/src/project/roll.rs). */
export const AS_NEEDED = 100_000;

type Board = Pick<BoardState, 'request' | 'origins'>;
const eachRoll = (request: NestRequest, to: (roll: RequestSheet) => RequestSheet): NestRequest => (
  request.sheets.some((s) => s.roll) ? { ...request, sheets: request.sheets.map((s) => (s.roll ? to(s) : s)) } : request);

/** The request with all that there is of its rolls. For the engine that is 0 while nobody said how much. */
export const wholeRolls = ({ request, origins }: Board, unsaid = AS_NEEDED): NestRequest => (
  eachRoll(request, (s) => ({ ...s, height_mm: origins[s.id!]?.length ?? unsaid })));

/** The request with each roll as long as the longest piece that a layout needs of it: up to the next centimetre, or inch. */
export function cutToLength(board: Board, layout: Layout, pieces: CutOff[], unit: Unit): NestRequest {
  const step = unit === 'in' ? 25.4 : 10;
  return eachRoll(wholeRolls(board), (s) => {
    const theirs = pieces.filter((p) => layout.sheets.some((t) => t.id === p.sheet_id && t.stock_id === s.id)).map((p) => p.length_mm);
    return theirs.length ? { ...s, height_mm: Math.min(s.height_mm, Math.ceil(Math.max(...theirs) / step - 1e-6) * step) } : s;
  });
}

/** What a layout that no check has seen yet needs of the rolls. */
export function piecesSoFar({ request }: Board, library: Library, layout: Layout): CutOff[] {
  if (!request.sheets.some((s) => s.roll)) return [];
  const bounds = layoutBounds(library, layout);
  return layout.sheets.flatMap(({ id, stock_id }) => {
    const roll = request.sheets.find((s) => s.roll && s.id === stock_id);
    const box = bounds.get(id);
    return roll && box ? [{ sheet_id: id, width_mm: roll.width_mm, length_mm: box[3] + roll.margins_mm.top + request.edge_spacing_mm }] : [];
  });
}

/** "4.75 m", or "187 in (5.2 yd)": rounded up, as too short is worse and nobody measures closer. */
export function rollLength(mm: number, unit: Unit): string {
  const up = (value: number, by: number) => Math.ceil(value * by - 1e-6) / by;
  const inches = up(fromMm(mm, 'in'), 1);
  return unit === 'in' ? `${inches} in (${up(inches / 36, 10)} yd)` : `${up(mm / 1000, 100)} m`;
}

/** How much of the roll a layout takes while the search runs: "3.7 m", or null when it is on sheets too. */
export function rollSoFar(board: Board, library: Library, layout: Layout, unit: Unit): string | null {
  const pieces = piecesSoFar(board, library, layout);
  if (!pieces.length || pieces.length < layout.sheets.length) return null;
  return rollLength(pieces.reduce((sum, p) => sum + p.length_mm, 0), unit);
}

/** "Cut 4.75 m off the roll." */
export function cutOffText(pieces: CutOff[], unit: Unit): string {
  const widths = [...new Set(pieces.map((p) => p.width_mm))];
  return widths.map((width) => {
    const lengths = pieces.filter((p) => p.width_mm === width).map((p) => rollLength(p.length_mm, unit));
    return `Cut ${lengths.join(' and ')} off the roll${widths.length > 1 ? ` that is ${withUnit(width, unit)} wide` : ''}.`;
  }).join(' ');
}

/** A sheet that is so long that it may well be a roll, whichever way round it was typed. */
export function maybeRoll({ width_mm, height_mm, roll, outline_mm, defects_mm }: RequestSheet): boolean {
  const [short, long] = [Math.min(width_mm, height_mm), Math.max(width_mm, height_mm)];
  return !roll && !outline_mm?.length && !defects_mm.length && long >= 5000 && long > 4.5 * short;
}
