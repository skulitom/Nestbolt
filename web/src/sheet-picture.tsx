import { pathData } from './preview';
import type { Point, RequestSheet } from './types';

/** A sheet as it lies, small: its shape, with its bad spots. */
export function SheetPicture({ sheet: { width_mm: w, height_mm: h, outline_mm = [], defects_mm } }: { sheet: Pick<RequestSheet, 'width_mm' | 'height_mm' | 'outline_mm' | 'defects_mm'> }) {
  const whole: Point[] = [[0, 0], [w, 0], [w, h], [0, h]];
  return (
    <svg class="sheet-picture" viewBox={`0 0 ${w} ${h}`} aria-hidden="true">
      <path class="stock" d={(outline_mm.length ? outline_mm : [{ outer: whole, holes: [] }]).map((p) => pathData({ outer: p.outer, holes: [] }, null, h)).join(' ')} />
      <path class="defect" d={[...outline_mm.flatMap((p) => p.holes.map((outer) => ({ outer, holes: [] }))), ...defects_mm].map((p) => pathData(p, null, h)).join(' ')} />
    </svg>
  );
}
