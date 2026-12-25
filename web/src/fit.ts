import type { LibraryPart, Point, Polygon, RequestPart, RequestSheet } from './types.js';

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

/** Sheets, by index, that stand upright where the first lies flat, or the other way round. Parts that follow a grain
 * would lie across it there, if the grain runs along the long side of both. */
export function turnedSheets(parts: Pick<RequestPart, 'rotations'>[], sheets: Pick<RequestSheet, 'width_mm' | 'height_mm'>[]): number[] {
  const follows = ({ rotations: r }: Pick<RequestPart, 'rotations'>) => r.kind === 'list' && r.degrees.length > 0
    && r.degrees.every((d) => (d - r.degrees[0]) % 180 === 0);
  if (!parts.some(follows)) return [];
  const lies = (s: Pick<RequestSheet, 'width_mm' | 'height_mm'>) => Math.sign(s.width_mm - s.height_mm);
  const first = sheets.map(lies).find((l) => l !== 0);
  return sheets.flatMap((s, i) => (lies(s) !== 0 && lies(s) !== first ? [i] : []));
}

/** The gap limit, in mm, that an import error asks for: the largest one it names, rounded up; null without one. */
export function suggestedGap(message: string): number | null {
  const gaps = [...message.matchAll(/enable Close gaps up to ([\d.]+) mm/g)].map((m) => Number(m[1]));
  const limit = Math.ceil(Math.max(0, ...gaps) * 1000 - 1e-6) / 1000;
  return limit > 0 && limit <= 1 ? limit : null;
}

/** The sheet turned a quarter turn counterclockwise, with its outline and defects. A plain sheet only swaps its sides. */
export function quarterTurn(sheet: Pick<RequestSheet, 'width_mm' | 'height_mm' | 'defects_mm' | 'outline_mm'>): Partial<RequestSheet> {
  const ring = (points: Point[]) => points.map(([x, y]): Point => [sheet.height_mm - y, x]);
  const turn = (areas: Polygon[]) => areas.map((a) => ({ ...a, outer: ring(a.outer), holes: a.holes?.map(ring) }));
  return { width_mm: sheet.height_mm, height_mm: sheet.width_mm, defects_mm: turn(sheet.defects_mm),
    ...(sheet.outline_mm?.length ? { outline_mm: turn(sheet.outline_mm) } : {}) };
}
