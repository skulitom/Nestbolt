import { expect, test } from '@playwright/test';
import { drawingChecks } from '../src/drawing-checks.js';
import { asChosen, carriedOver, choicesOfAll } from '../src/import-choices.js';
import { drawingNote } from '../src/cutting-list.js';
import type { ImportEntry, ImportReport, Library, NestRequest } from '../src/types.js';

const file = 'Panel #4.svg';
const source = { entity: 'path', layer: 'CUT', id: 'Corner slot' };
function job(entries?: ImportEntry[]) {
  const library: Library = {
    version: 1, tolerance: 0.005, warnings: [],
    parts: [{ source: file + '#frame', id: 'panel', holes: [], polygon: { outer: [[0, 0], [20, 0], [0, 20]], holes: [] },
      area_mm2: 200, bounds_mm: [0, 0, 20, 20] }],
    imports: [{ file, options: { layers: ['cut'], unticked: ['notes'] }, report: {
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

test('a warning goes with its layer only when someone took that layer out by hand', () => {
  const current = job([{ kind: 'unknown_block', source: { entity: 'INSERT', layer: 'Holes' }, block: 'SLOT' }]);
  const [drawing] = current.library.imports!;
  const said = () => [...drawingChecks(current).get(file) ?? []].join(' ').includes('SLOT');
  // Other boxes were ticked or unticked. Holes never was, since nothing but the block is on it.
  for (const options of [undefined, {}, { layers: ['cut'] }, { layers: ['cut', 'Sketch'], unticked: [] }, { layers: ['cut'], unticked: ['Notes'] }]) {
    drawing.options = options;
    expect(said(), JSON.stringify(options)).toBe(true);
  }
  drawing.options = { layers: ['cut'], unticked: ['HOLES'] };
  expect(said()).toBe(false);
  // Ticked again, or chosen automatically again because nothing was left to cut.
  drawing.options = { layers: ['cut', 'holes'], unticked: ['Holes'] };
  expect(said()).toBe(true);
  drawing.options = { unticked: ['Holes'] };
  expect(said()).toBe(true);
  // Not cut, since it is engraved or a sheet outline: a missing pocket or outline matters as much.
  for (const kind of ['engraveLayers', 'sheetLayers'] as const) {
    drawing.options = { layers: ['cut'], unticked: ['Holes'], [kind]: ['HOLES'] };
    expect(said(), kind).toBe(true);
  }
});

test('boards that are put together leave a layer out only if each of them did', () => {
  const board = (...unticked: string[]) => ({ file: 'job.dxf', options: { layers: ['CUT'], unticked } }) as unknown as Parameters<typeof choicesOfAll>[0];
  const both = (a: ReturnType<typeof board>, b: ReturnType<typeof board>) => choicesOfAll(a, [a, b]).options;
  expect(both(board('HOLES'), board('NOTES'))).toMatchObject({ layers: ['CUT'], unticked: [] });
  expect(both(board('HOLES', 'NOTES'), board('NOTES'))).toMatchObject({ layers: ['CUT'], unticked: ['NOTES'] });
  expect(both(board('HOLES', 'NOTES'), board('NOTES', 'HOLES'))).toMatchObject({ layers: ['CUT'], unticked: ['HOLES', 'NOTES'] });
});

test('a layer is new when the version before had no outline on it, also for who unticked it then', () => {
  const report = (holes: number | null) => ({ layers: [{ name: 'CUT', entities: 1, geometry_entities: 1, selected_entities: 1 },
    ...(holes === null ? [] : [{ name: 'Holes', entities: 1, geometry_entities: holes, selected_entities: 0 }])], colors: [] }) as unknown as ImportReport;
  const next = (unticked: string[], now: number, last?: number | null) => carriedOver('a.dxf', { layers: ['CUT'], unticked }, report(now), last === undefined ? undefined : report(last));
  for (const last of [0, null]) for (const unticked of [[], ['Notes'], ['HOLES', 'Notes']]) {
    const { choice, notes } = next(unticked, 1, last);
    expect(notes).toEqual(['a.dxf: layer Holes is new in the drawing and is not cut, since other cut layers were chosen for it']);
    for (const kept of [choice, asChosen(choice)]) expect(kept).toMatchObject({ layers: ['CUT'], unticked: unticked.filter((name) => name === 'Notes') });
  }
  // It had outlines then, has none now, or nobody knows what the version before had.
  for (const [now, last] of [[1, 1], [0, 0], [0, 1], [1, undefined]] as const)
    expect(next(['HOLES'], now, last)).toEqual({ choice: { layers: ['CUT'], unticked: ['HOLES'] }, notes: [] });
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
