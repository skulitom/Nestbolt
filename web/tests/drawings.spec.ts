import { expect, test } from '@playwright/test';
import { onEveryBoard, rowIds, withDrawings, withoutFiles } from '../src/drawings.js';
import { boardsOf, emptyJob, split, switchBoard, withBoards } from '../src/job.js';
import type { Job, OtherBoard } from '../src/job.js';
import type { ImportReport, Library, LibraryPart, NestResult, RequestPart } from '../src/types.js';

// What reading drawings makes of a job with material tabs, without the app: a drawing belongs to all tabs that have it.

const report = (...layers: string[]) => ({ silent_join_mm: 0.005, close_gaps_mm: null, closed_gaps: [], open_contours: [],
  layers: layers.map((name) => ({ name, entities: 1, geometry_entities: 1, selected_entities: 1 })) }) as ImportReport;
/** A drawing as it was read: a part for each layer that is named, `size` wide. */
const drawing = (file: string, size: number, ...layers: string[]): Library => ({ version: 1, tolerance: 0.005, warnings: [`${file}: as wide as ${size}`],
  imports: [{ file, report: report(...new Set(layers)) }],
  parts: layers.map((layer, i): LibraryPart => ({ id: `${file.split('.')[0]}-${i + 1}`, source: `${file}#${layer}:${i + 1}`, area_mm2: size * 10, holes: [],
    bounds_mm: [0, 0, size, 10], polygon: { outer: [[0, 0], [size, 0], [size, 10], [0, 10]], holes: [] } })) });
const mirrored = (part: LibraryPart): LibraryPart => ({ ...part, id: `${part.id}-mirrored`, source: `${part.source} (mirrored)` });
const opened = (job: Job, ...read: Library[]) => withDrawings(job, read, [], true);
const again = (job: Job, ...read: Library[]) => withDrawings(job, read, [], false);
/** "Birch *, 2 a-1 (100)" for each tab: its rows, and how wide the drawing of each is. */
const tabs = (job: Job) => boardsOf(job).map((b) => [`${b.label}${job.board?.label === b.label ? ' *' : ''}`,
  ...b.request.parts.map((p) => `${p.quantity} ${p.id} (${b.library!.parts.find((q) => q.id === p.id)?.bounds_mm[2]})`)].filter(Boolean).join(', '));
const by = (job: Job, label: string, change: (b: OtherBoard) => OtherBoard): Job => withBoards(job, boardsOf(job).map((b) => (b.label === label ? change(b) : b)));
const row = (job: Job, label: string, id: string, to: Partial<RequestPart> | null): Job => by(job, label, (b) => (
  { ...b, request: { ...b.request, parts: b.request.parts.flatMap((p) => (p.id !== id ? [p] : to ? [{ ...p, ...to }] : [])) } }));
/** Tabs as a parts list makes them: each has the parts that are named, and what is known of every drawing. */
const byMaterial = (job: Job, materials: Record<string, Record<string, number>>): Job => withBoards(job, Object.entries(materials).map(([label, rows], at) => {
  const [one] = boardsOf(job);
  return { ...one, label, at, library: { ...one.library!, parts: one.library!.parts.filter((p) => p.id in rows) },
    request: { ...one.request, parts: one.request.parts.filter((p) => p.id in rows).map((p) => ({ ...p, quantity: rows[p.id] })) } };
}));
const to = (job: Job, label: string) => switchBoard(job, job.boards.find((b) => b.label === label)!);
const nested = (seed: number): NestResult => ({ layout: { version: 1, units: 'mm', sheets: [], placements: [] }, seed, seconds: 1,
  validation: { valid: true, violation_count: 0, violations: [], metrics: null }, repeatable: false, parts_in_holes: 0 });
const order = () => byMaterial(opened(emptyJob(), drawing('a.dxf', 100, 'CUT'), drawing('b.dxf', 200, 'CUT'), drawing('c.dxf', 300, 'CUT')),
  { Birch: { 'a-1': 2, 'b-1': 3 }, MDF: { 'a-1': 5, 'c-1': 4 } });

test('a drawing that is read again is replaced on every tab that has it, and comes to no other', () => {
  const job = row(order(), 'MDF', 'c-1', { rotations: { kind: 'free' } });
  expect(tabs(job)).toEqual(['Birch *, 2 a-1 (100), 3 b-1 (200)', 'MDF, 5 a-1 (100), 4 c-1 (300)']);
  // One that only the other tab has, whether it is opened again or read again for an answer.
  for (const read of [opened, again]) {
    const next = read(job, drawing('c.dxf', 333, 'CUT'));
    expect(tabs(next)).toEqual(['Birch *, 2 a-1 (100), 3 b-1 (200)', 'MDF, 5 a-1 (100), 4 c-1 (333)']);
    expect(next.boards[0].request.parts[1].rotations).toEqual({ kind: 'free' });
    // What the import has to say is there once, on both.
    expect(boardsOf(next).map((b) => b.library!.warnings)).toEqual(Array(2).fill(['a.dxf: as wide as 100', 'b.dxf: as wide as 200', 'c.dxf: as wide as 333']));
    expect(boardsOf(next).map((b) => b.library!.imports!.map((r) => r.file))).toEqual(Array(2).fill(['a.dxf', 'b.dxf', 'c.dxf']));
  }
  // One that both have. Each keeps its quantity, and its place in the table.
  expect(tabs(again(job, drawing('a.dxf', 111, 'CUT')))).toEqual(['Birch *, 2 a-1 (111), 3 b-1 (200)', 'MDF, 5 a-1 (111), 4 c-1 (300)']);
  // All of them.
  expect(tabs(again(job, drawing('a.dxf', 1, 'CUT'), drawing('b.dxf', 2, 'CUT'), drawing('c.dxf', 3, 'CUT'))))
    .toEqual(['Birch *, 2 a-1 (1), 3 b-1 (2)', 'MDF, 5 a-1 (1), 4 c-1 (3)']);
  // A new one goes on the tab on screen.
  expect(tabs(opened({ ...to(job, 'MDF'), sets: 3 }, drawing('d.dxf', 400, 'CUT')))).toEqual(['Birch, 2 a-1 (100), 3 b-1 (200)', 'MDF *, 5 a-1 (100), 4 c-1 (300), 3 d-1 (400)']);
});

test('the layout of a tab stays unless its drawings changed', () => {
  const both = to({ ...to({ ...order(), result: nested(1) }, 'MDF'), result: nested(2) }, 'Birch');
  const seeds = (job: Job) => boardsOf(job).map((b) => b.result?.seed);
  expect(seeds(again(both, drawing('c.dxf', 333, 'CUT')))).toEqual([1, undefined]);
  expect(seeds(again(both, drawing('c.dxf', 300, 'CUT')))).toEqual([1, 2]);
});

test('a new part of a drawing goes where the others are', () => {
  const sheet = (n: number) => drawing('kitchen.dxf', 100, ...Array(n).fill('CUT'));
  const all = opened(emptyJob(), sheet(2), drawing('b.dxf', 200, 'CUT'));
  // Where all of the drawing is, it is so afterwards.
  expect(tabs(opened(byMaterial(all, { Birch: { 'b-1': 1 }, MDF: { 'kitchen-1': 2, 'kitchen-2': 2 }, Oak: { 'kitchen-1': 7, 'kitchen-2': 7 } }), sheet(3))))
    .toEqual(['Birch *, 1 b-1 (200)', 'MDF, 2 kitchen-1 (100), 2 kitchen-2 (100), 1 kitchen-3 (100)', 'Oak, 7 kitchen-1 (100), 7 kitchen-2 (100), 1 kitchen-3 (100)']);
  // Otherwise it comes once: on the tab on screen if that has something of the drawing, or on the first that has.
  const apart = byMaterial(all, { Birch: { 'b-1': 1 }, MDF: { 'kitchen-1': 2 }, Oak: { 'kitchen-2': 7 } });
  expect(tabs(opened(apart, sheet(3)))).toEqual(['Birch *, 1 b-1 (200)', 'MDF, 2 kitchen-1 (100), 1 kitchen-3 (100)', 'Oak, 7 kitchen-2 (100)']);
  expect(tabs(opened(to(apart, 'Oak'), sheet(3)))).toEqual(['Birch, 1 b-1 (200)', 'MDF, 2 kitchen-1 (100)', 'Oak *, 7 kitchen-2 (100), 1 kitchen-3 (100)']);
  // A part that is no longer in it goes from every tab, and the tab stays.
  expect(tabs(opened(apart, sheet(1)))).toEqual(['Birch *, 1 b-1 (200)', 'MDF, 2 kitchen-1 (100)', 'Oak']);
});

test('tabs that were made from layers go on following the layers', () => {
  const layers = split(opened(emptyJob(), drawing('box.dxf', 100, '18MM', '18MM', '6MM')));
  const job = row(layers, '6MM', 'box-3', { quantity: 4 });
  expect(tabs(job)).toEqual(['18MM *, 1 box-1 (100), 1 box-2 (100)', '6MM, 4 box-3 (100)']);
  // The second part is drawn on the other layer now, and there is one more.
  expect(tabs(opened(job, drawing('box.dxf', 120, '18MM', '6MM', '6MM', '18MM'))))
    .toEqual(['18MM *, 1 box-1 (120), 1 box-4 (120)', '6MM, 1 box-2 (120), 4 box-3 (120)']);
  // A layer without a tab is not lost.
  expect(tabs(opened(to(job, '6MM'), drawing('box.dxf', 120, '18MM', '18MM', '6MM', '3MM'))))
    .toEqual(['18MM, 1 box-1 (120), 1 box-2 (120)', '6MM *, 4 box-3 (120), 1 box-4 (120)']);
});

test('what was taken out of the table comes back when its drawing is opened, not with an answer', () => {
  const out = row(row(order(), 'MDF', 'a-1', null), 'MDF', 'c-1', null);
  expect(tabs(again(out, drawing('c.dxf', 333, 'CUT')))).toEqual(['Birch *, 2 a-1 (100), 3 b-1 (200)', 'MDF']);
  expect(boardsOf(again(out, drawing('c.dxf', 333, 'CUT'))).map((b) => b.library!.warnings.at(-1))).toEqual(Array(2).fill('c.dxf: as wide as 333'));
  expect(tabs(again(out, drawing('a.dxf', 111, 'CUT')))).toEqual(['Birch *, 2 a-1 (111), 3 b-1 (200)', 'MDF']);
  expect(tabs(opened(out, drawing('c.dxf', 333, 'CUT')))).toEqual(['Birch *, 2 a-1 (100), 3 b-1 (200), 1 c-1 (333)', 'MDF']);
  // One of two parts of a drawing goes back to its own tab.
  const two = byMaterial(opened(emptyJob(), drawing('k.dxf', 100, 'CUT', 'CUT', 'CUT')), { Birch: { 'k-3': 1 }, MDF: { 'k-1': 5, 'k-2': 6 } });
  expect(tabs(again(row(two, 'MDF', 'k-2', null), drawing('k.dxf', 111, 'CUT', 'CUT', 'CUT')))).toEqual(['Birch *, 1 k-3 (111)', 'MDF, 5 k-1 (111), 1 k-2 (111)']);
});

test('a drawing that does not open leaves every tab, and is back in its places when it does', () => {
  const broken = { file: 'a.dxf', message: 'an open path' };
  const without = withDrawings(order(), [], [broken], true);
  expect(tabs(without)).toEqual(['Birch *, 3 b-1 (200)', 'MDF, 4 c-1 (300)']);
  expect(boardsOf(without).map((b) => [b.library!.imports!.length, b.library!.warnings.length])).toEqual([[2, 2], [2, 2]]);
  expect(without.failures).toMatchObject([broken]);
  const back = ['Birch *, 3 b-1 (200), 2 a-1 (111)', 'MDF, 4 c-1 (300), 5 a-1 (111)'];
  // By another choice, by a better version, and after it failed twice.
  expect(tabs(again(without, drawing('a.dxf', 111, 'CUT')))).toEqual(back);
  expect(tabs(opened(without, drawing('a.dxf', 111, 'CUT')))).toEqual(back);
  const twice = withDrawings(without, [], [{ ...broken, message: 'another' }], true);
  expect(twice.failures).toMatchObject([{ message: 'another' }]);
  expect(tabs(opened(twice, drawing('a.dxf', 111, 'CUT')))).toEqual(back);
  expect([...rowIds(twice)].sort()).toEqual(['a-1', 'b-1', 'c-1']);
  // It stays listed until it opens, whatever is done with others. One that never had parts goes when others are opened.
  const other = { file: 'new.dxf', message: 'an open path' };
  const both = withDrawings(without, [], [other], true);
  expect(both.failures.map((f) => f.file)).toEqual(['a.dxf', 'new.dxf']);
  expect(again(both, drawing('b.dxf', 222, 'CUT')).failures.map((f) => f.file)).toEqual(['a.dxf', 'new.dxf']);
  expect(opened(both, drawing('b.dxf', 222, 'CUT')).failures.map((f) => f.file)).toEqual(['a.dxf']);
  expect(tabs(opened(opened(both, drawing('b.dxf', 222, 'CUT')), drawing('a.dxf', 111, 'CUT')))).toEqual(['Birch *, 3 b-1 (222), 2 a-1 (111)', 'MDF, 4 c-1 (300), 5 a-1 (111)']);
  expect(tabs(withoutFiles(order(), ['a.dxf', 'c.dxf']))).toEqual(['Birch *, 3 b-1 (200)', 'MDF']);
});

test('a mirror image stays on the tab that has it', () => {
  const plain = order();
  const copy = mirrored(plain.boards[0].library!.parts[0]);
  const job = by(plain, 'MDF', (b) => ({ ...b, library: { ...b.library!, parts: [b.library!.parts[0], copy, b.library!.parts[1]] },
    request: { ...b.request, parts: [b.request.parts[0], { ...b.request.parts[0], id: copy.id, quantity: 6, allow_mirror: true }, b.request.parts[1]] } }));
  const next = drawing('a.dxf', 111, 'CUT', 'CUT');
  next.parts.splice(1, 0, mirrored(next.parts[0]));
  expect(tabs(again(job, next))).toEqual(['Birch *, 2 a-1 (111), 1 a-2 (111), 3 b-1 (200)', 'MDF, 5 a-1 (111), 6 a-1-mirrored (111), 1 a-2 (111), 4 c-1 (300)']);
  // Engraving cannot be mirrored in place.
  next.parts[1] = { ...next.parts[1], artwork: { contour_colors: [], elements: [{ svg: '<path/>', transform: [1, 0, 0, 1, 0, 0] }] } };
  expect(boardsOf(again(job, next))[1].request.parts.map((p) => p.allow_mirror)).toEqual([false, false, false, false]);
  expect(boardsOf(job)[1].request.parts[1].allow_mirror).toBe(true);
});

test('without tabs, a drawing takes the place of the one before', () => {
  const job = row(opened(emptyJob(), drawing('a.dxf', 100, 'CUT'), drawing('b.dxf', 200, 'CUT')), '', 'a-1', { quantity: 7 });
  expect(tabs(opened(job, drawing('a.dxf', 111, 'CUT', 'CUT')))).toEqual(['7 a-1 (111), 1 a-2 (111), 1 b-1 (200)']);
  expect([job.board, job.boards, opened(job, drawing('a.dxf', 111, 'CUT')).board]).toEqual([null, [], null]);
});

test('what is chosen for a drawing is chosen on every tab', () => {
  const choices = { 'a.dxf': { engraveLayers: ['DRILL'] } };
  expect(boardsOf(onEveryBoard(order(), { choices })).map((b) => b.choices)).toEqual([choices, choices]);
});
