import { FILL_COUNT } from './types.js';
import type { LibraryPart, RequestSheet } from './types.js';

/** The quantity "As many as fit" asks for: one more than the sheet's area can hold, so the sheet sets the count and
 * the quantity stays a cap the search never reaches (the core's area bound, crates/core/src/sheets/fill_count.rs).
 * Copies never overlap, so no more than this can fit; at most the parts table's 10,000. */
export function fillQuantity(part: Pick<LibraryPart, 'area_mm2'>, sheet: Pick<RequestSheet, 'width_mm' | 'height_mm' | 'margins_mm'>): number {
  const m = sheet.margins_mm;
  const usable = Math.max(0, sheet.width_mm - m.left - m.right) * Math.max(0, sheet.height_mm - m.bottom - m.top);
  if (!(part.area_mm2 > 0)) return 10000;
  return Math.min(10000, Math.floor(usable / part.area_mm2 * (1 + 1e-9)) + 1);
}

/** The engine's reason, in the words `report.json` and the MCP reply use for it, told for the search that ran: the
 * count search keeps its last checked count, and no general search runs after it. */
export function searchNote(reason: string, algorithm?: string): string {
  if (algorithm !== FILL_COUNT) return `The fixed-sheet search did not apply (${reason}), so the general search ran instead.`;
  const stopped = 'the count search stopped: ';
  return reason.startsWith(stopped)
    ? `The count search stopped (${reason.slice(stopped.length)}), so the layout keeps the last count it checked.`
    : `The count search could not add copies (${reason}), so the layout keeps the copies it had checked.`;
}

/** The result line of the count search; null after any other search. */
export function fillCountLine(algorithm: string | undefined, placed: number, requested: number): string | null {
  if (algorithm !== FILL_COUNT) return null;
  const copies = `${placed} ${placed === 1 ? 'copy' : 'copies'}`;
  return placed >= requested
    ? `All ${copies} fit on one sheet.`
    : `${copies} fit on one sheet: the most the count search found in the time you set.`;
}
