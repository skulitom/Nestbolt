import type { Layout, Library, Mode, NestRequest, NestResult } from './types.js';

/** The native objective, including original part area rather than lead waste. */
export function betterResult(candidate: NestResult, incumbent: NestResult, mode: Mode): boolean {
  const key = (r: NestResult): number[] => {
    const m = r.validation.metrics;
    if (!r.validation.valid || !m) return [Infinity, Infinity];
    if (mode === 'fill_priority') return [-m.placed_priority, -m.placed_area, m.material_area];
    if (mode === 'fill_area') return [-m.placed_area, m.material_area];
    return [m.sheets_used, m.material_area];
  };
  const a = key(candidate), b = key(incumbent);
  for (let i = 0; i < a.length; i++) {
    if (a[i] !== b[i]) return a[i] < b[i];
  }
  return false;
}

/** Whether a layout from a running search replaces the one on screen; those come with their material and no report.
 * A fill uses more material as it places more, so there what is placed goes first, as in `betterResult`. */
export function replacesShown(candidate: { layout: Layout; material: number }, shown: { layout: Layout; material: number },
  library: Library, request: NestRequest): boolean {
  if (request.mode === 'fill_area' || request.mode === 'fill_priority') {
    const area = new Map(library.parts.map((p) => [p.id, p.area_mm2]));
    const priority = new Map(request.parts.map((p) => [p.id, p.priority]));
    const total = (layout: Layout, of: Map<string, number | undefined>) =>
      layout.placements.reduce((sum, p) => sum + (of.get(p.part_id) ?? 1), 0);
    for (const of of request.mode === 'fill_priority' ? [priority, area] : [area]) {
      const gain = total(candidate.layout, of) - total(shown.layout, of);
      // The same copies in another order can add up to a last digit's difference.
      if (Math.abs(gain) > 1e-9 * total(shown.layout, of)) return gain > 0;
    }
  }
  return candidate.material <= shown.material;
}
