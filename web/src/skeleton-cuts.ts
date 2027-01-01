import type { NestRequest, RequestSheet, SkeletonCutsOptions } from './types.js';
import type { LengthLimits } from './units.js';

/** The width of cut that the engine takes for them, and the one it takes by itself. */
export const SKELETON_KERF = { mm: { min: 0.05, max: 20, step: 0.05 }, in: { min: 0.002, max: 0.7874, step: 0.001 } } satisfies LengthLimits;
export const USUAL_KERF = 0.3;
export const isPieces = (n: unknown) => Number.isInteger(n) && (n as number) >= 2 && (n as number) <= 50;
export const isKerf = (mm: unknown) => mm === undefined
  || (typeof mm === 'number' && mm >= SKELETON_KERF.mm.min && mm <= SKELETON_KERF.mm.max);
/** Whether the engine takes these settings. */
export const isSkeletonCuts = (cuts: SkeletonCutsOptions | undefined): cuts is SkeletonCutsOptions => !!cuts
  && ['horizontal', 'vertical'].includes(cuts.direction) && isPieces(cuts.pieces) && isKerf(cuts.kerf_mm);

/** Across the sheet's short side, so that the pieces are not long strips. */
export const firstSkeletonCuts = (sheet: RequestSheet): SkeletonCutsOptions =>
  ({ direction: sheet.height_mm >= sheet.width_mm ? 'horizontal' : 'vertical', pieces: 4 });

/** The width of the cut, where the job names one for its lead-ins or common lines, or 0. */
export const knownKerf = (request: NestRequest) => request.lead_in?.kerf_mm || request.common_line?.kerf_mm || 0;
/** What the engine is asked for. It refuses another width of cut than the one that the job names, so one that was typed
 * before waits until the job names none. */
export function askedCuts(request: NestRequest, cuts: SkeletonCutsOptions | undefined): SkeletonCutsOptions | undefined {
  const known = knownKerf(request), asked = cuts && known ? { direction: cuts.direction, pieces: cuts.pieces } : cuts;
  return isSkeletonCuts(asked) && isKerf(known || undefined) ? asked : undefined;
}
