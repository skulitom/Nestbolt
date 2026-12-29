import { expect, test } from '@playwright/test';
import { drawingChecks } from '../src/drawing-checks.js';
import { drawingNote } from '../src/cutting-list.js';
import type { ImportEntry, Library, NestRequest } from '../src/types.js';

const file = 'Panel #4.svg';
const source = { entity: 'path', layer: 'CUT', id: 'Corner slot' };
function job(entries?: ImportEntry[]) {
  const library: Library = {
    version: 1, tolerance: 0.005, warnings: [],
    parts: [{ source: file + '#frame', id: 'panel', holes: [], polygon: { outer: [[0, 0], [20, 0], [0, 20]], holes: [] },
      area_mm2: 200, bounds_mm: [0, 0, 20, 20] }],
    imports: [{ file, options: { layers: ['cut'] }, report: {
      entries, silent_join_mm: 0.05, close_gaps_mm: null, open_contours: [], closed_gaps: [],
    } }],
  };
  const request: NestRequest = { mode: 'all', sheets: [], spacing_mm: 1, edge_spacing_mm: 1,
    parts: [{ id: 'panel', quantity: 3, rotations: { kind: 'free' }, allow_mirror: false, priority: 1 }] };
  return { library, request };
}

test('the handoff distinguishes unreadable geometry from normal import choices and successful repairs', () => {
  expect(drawingChecks(job()).size).toBe(0); // Older project without structured diagnostics.
  const normal: ImportEntry[] = [
    { kind: 'gap_closed', gap: 0 }, { kind: 'units_missing' },
    { kind: 'not_selected', layer: 'BEND', color: '#00ff00', count: 2 },
    { kind: 'skipped', source, reason: 'not_cut_geometry', count: 1 },
    { kind: 'skipped', source: { ...source, layer: 'Notes' }, reason: 'unsupported', count: 1 },
    { kind: 'rational_spline_approximated', source, within_mm: 0.005 },
  ];
  expect(drawingChecks(job(normal)).size).toBe(0);
  for (const reason of ['invalid_spline', 'rational_spline', 'unsupported'] as const) {
    const current = job([...normal, { kind: 'skipped', source, reason, count: 1 }]);
    expect(drawingChecks(current).get(file)?.join(' ')).toContain('Corner slot');
    current.request.parts = [];
    expect(drawingChecks(current).size).toBe(0);
  }
});

test('the ZIP note includes every distinct missing reference without leaking external paths', () => {
  const refs = Array.from({ length: 7 }, (_, i) => `#cut-${i}`);
  const checks = drawingChecks(job([...refs, refs[0], 'file:///private/location/slot.svg'].map(href => ({
    kind: 'unresolved_use', source, href,
  }))));
  const note = drawingNote(checks, []);
  for (const ref of refs) expect(note.split(ref)).toHaveLength(2);
  expect(note).not.toContain('private');
});
