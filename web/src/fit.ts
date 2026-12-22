import type { LibraryPart, RequestPart, RequestSheet } from './types.js';

export const partSize = (part: LibraryPart): [number, number] => {
  const [x0, y0, x1, y1] = part.bounds_mm;
  return [x1 - x0, y1 - y0];
};

/** Certainly larger than every sheet inside its margins, so that it can be said before a search. Only quarter turns
 * are judged; a part that may turn otherwise is left to the engine, and so is edge spacing. */
export function fitsNoSheet(part: LibraryPart, wanted: RequestPart, sheets: RequestSheet[]): boolean {
  const r = wanted.rotations;
  if (r.kind !== 'list' || !r.degrees.length || r.degrees.some((d) => d % 90 !== 0) || !sheets.length) return false;
  const [w, h] = partSize(part);
  const upright = r.degrees.some((d) => d % 180 === 0);
  const turned = r.degrees.some((d) => d % 180 !== 0);
  return !sheets.some((s) => {
    const width = s.width_mm - s.margins_mm.left - s.margins_mm.right + 1e-3;
    const height = s.height_mm - s.margins_mm.bottom - s.margins_mm.top + 1e-3;
    return (upright && w <= width && h <= height) || (turned && h <= width && w <= height);
  });
}

/** The gap limit, in mm, that an import error asks for: the largest one it names, rounded up; null without one. */
export function suggestedGap(message: string): number | null {
  const gaps = [...message.matchAll(/enable Close gaps up to ([\d.]+) mm/g)].map((m) => Number(m[1]));
  const limit = Math.ceil(Math.max(0, ...gaps) * 1000 - 1e-6) / 1000;
  return limit > 0 && limit <= 1 ? limit : null;
}
