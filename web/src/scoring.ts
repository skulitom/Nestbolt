import type { Layout, Library, Mode, NestRequest, NestResult } from './types.js';

/** Keep the best checked layout even if a worker stopped early. A replay of
 * the whole search can pick a different winner if any seed did not finish. */
export function bestCheckedResult(runs: PromiseSettledResult<NestResult>[], mode: Mode): NestResult {
  const ok = runs.flatMap((s) => (s.status === 'fulfilled' && s.value.validation.valid ? [s.value] : []));
  if (!ok.length) {
    const failure = runs.find((s) => s.status === 'rejected');
    throw failure?.reason ?? new Error('no valid layout');
  }
  const best = ok.reduce((a, b) => betterResult(b, a, mode) ? b : a);
  return best.repeatable && (ok.length !== runs.length || !ok.every(r => r.repeatable))
    ? { ...best, repeatable: false } : best;
}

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
 * What is placed goes first: a fill uses more material as it places more, and around locked parts the search can show
 * a layout before every copy has a place. */
export function replacesShown(candidate: { layout: Layout; material: number }, shown: { layout: Layout; material: number },
  library: Library, request: NestRequest): boolean {
  const area = new Map(library.parts.map((p) => [p.id, p.area_mm2]));
  const priority = new Map(request.parts.map((p) => [p.id, p.priority]));
  const copies = new Map<string, number>(); // every copy counts one
  const total = (layout: Layout, of: Map<string, number | undefined>) =>
    layout.placements.reduce((sum, p) => sum + (of.get(p.part_id) ?? 1), 0);
  for (const of of request.mode === 'fill_priority' ? [priority, area] : request.mode === 'fill_area' ? [area] : [copies]) {
    const gain = total(candidate.layout, of) - total(shown.layout, of);
    // The same copies in another order can add up to a last digit's difference.
    if (Math.abs(gain) > 1e-9 * total(shown.layout, of)) return gain > 0;
  }
  return candidate.material <= shown.material;
}

/** How many copies a layout still lacks when every part is to be placed; 0 for a fill, which may leave some out. */
export function missingCopies(layout: Layout, request: NestRequest): number {
  if (request.mode !== 'all') return 0;
  return Math.max(0, request.parts.reduce((sum, p) => sum + p.quantity, 0) - layout.placements.length);
}
