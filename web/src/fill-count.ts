import { FILL_COUNT } from './types.js';
import type { LibraryPart, NestRequest, RequestSheet } from './types.js';

/** Why the count search would not run for this request, in the words the "As many as fit" button shows; null when it
 * should. It follows the core's test, `fill_count::eligible` (crates/core/src/sheets/fill_count.rs), as far as the
 * app can see it: one design, one rectangular sheet size, no search bonus, and with defects or locked parts (which
 * the kept sheet's search takes as defects) an edge spacing no larger than the part spacing. The core adds curve
 * allowances the app cannot see, so this errs towards blocking: drawn tool paths (no part spacing) with defects or
 * locks are blocked outright. */
export function fillCountBlocker(request: NestRequest, locked = false): string | null {
  if (request.parts.length !== 1) return 'Keep one design to fill a sheet with copies of it.';
  if (request.sheets.length !== 1) return 'Keep one sheet size to fill it with copies of this design.';
  const [sheet] = request.sheets;
  if (sheet.roll) return 'A roll is as long as the parts need. To fill a piece of it, enter that piece as a sheet.';
  if (sheet.outline_mm?.length) return 'The count search needs a rectangular sheet: press “Use the full rectangle” at this one, or choose another.';
  if (request.common_line?.search_bonus) return 'Turn off Search for more shared cuts: the count search does not use it.';
  const obstacles = sheet.defects_mm.length > 0 || locked;
  if (obstacles && request.common_line?.tool_paths) {
    return 'With drawn tool paths, the count search needs a sheet with no defects or locked parts.';
  }
  const partSpacing = request.common_line ? (request.common_line.kerf_mm ?? 0) : request.spacing_mm;
  if (obstacles && request.edge_spacing_mm > partSpacing) {
    return `With defects or locked parts, the count search needs an edge spacing no larger than the ${request.common_line ? 'kerf' : 'part spacing'}.`;
  }
  return null;
}

/** The quantity "As many as fit" asks for: one more than can possibly fit, so the sheet sets the count and the
 * quantity stays a cap the search never reaches. Copies stay at least `spacingMm` apart, so each copy grown by half
 * of it is disjoint from the others and lies in the usable rectangle grown the same way; by the Brunn-Minkowski
 * inequality a grown copy covers at least (sqrt(A) + sqrt(pi) * spacing / 2)^2. With no spacing this is the core's
 * area bound. A lower quantity matters: the first layout tries every copy up to it. At most the table's 10,000. */
export function fillQuantity(part: Pick<LibraryPart, 'area_mm2'>, sheet: Pick<RequestSheet, 'width_mm' | 'height_mm' | 'margins_mm'>,
  spacingMm = 0): number {
  const m = sheet.margins_mm, s = Math.max(0, spacingMm);
  const usable = (Math.max(0, sheet.width_mm - m.left - m.right) + s) * (Math.max(0, sheet.height_mm - m.bottom - m.top) + s);
  if (!(part.area_mm2 > 0)) return 10000;
  const grown = (Math.sqrt(part.area_mm2) + Math.sqrt(Math.PI) * s / 2) ** 2;
  return Math.min(10000, Math.floor(usable / grown * (1 + 1e-9)) + 1);
}

/** The engine's reason, in the words `report.json` and the MCP reply use for it, told for the search that ran: the
 * count search keeps its last checked count, and no general search runs after it. Null when there is nothing to say:
 * several sheet sizes, an outline or filled sheets always take the general search, and nothing went wrong then. */
export function searchNote(reason: string, algorithm?: string): string | null {
  const stopped = 'the count search stopped: ';
  if (reason.startsWith(stopped)) {
    return `The count search stopped (${reason.slice(stopped.length)}), so the layout keeps the last count it checked.`;
  }
  if (algorithm !== FILL_COUNT && reason.startsWith('sheet separation supports ')) return null;
  if (algorithm !== FILL_COUNT) return `The fixed-sheet search did not apply (${reason}), so the general search ran instead. The layout is checked the same way.`;
  return `The count search could not add copies (${reason}), so the layout keeps the copies it had checked.`;
}

/** The result line of the count search, for a valid layout only; null after any other search. */
export function fillCountLine(result: { algorithm?: string; valid: boolean; placed: number; requested: number; sheets: number }): string | null {
  const { algorithm, valid, placed, requested, sheets } = result;
  if (algorithm !== FILL_COUNT || !valid) return null;
  if (placed === 0) return 'No copy of this design fits on the sheet.';
  if (sheets !== 1) return null;
  if (placed >= requested) return placed === 1 ? 'The one copy fits on one sheet.' : `All ${placed} copies fit on one sheet.`;
  return `${placed} ${placed === 1 ? 'copy fits' : 'copies fit'} on one sheet: the most the count search found in the time you set.`;
}

/** Whether this request is the count search's: it never reads Quick initial layout, so the app does not offer it. */
export const isCountSearch = (request: NestRequest, keeping: number) =>
  request.mode === 'fill_area' && !fillCountBlocker(request, keeping > 0) && request.sheets[0]?.count === 1;
