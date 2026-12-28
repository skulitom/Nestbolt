import { expect, test } from '@playwright/test';
import { fileURLToPath } from 'node:url';
import { canFinishOnPreview, defaultWorkers, workersFor } from '../src/worker-policy.js';
import type { Library, LibraryPart, NestRequest, Point, Polygon } from '../src/types.js';

const circle = (count: number, radius: number): Point[] => Array.from({ length: count }, (_, i) =>
  [radius * Math.cos(i * 2 * Math.PI / count), radius * Math.sin(i * 2 * Math.PI / count)]);
const part = (id: string, polygon: Polygon, components?: Polygon[]): LibraryPart =>
  ({ id, source: 'authored worker-policy fixture', polygon, components, holes: [], area_mm2: 1, bounds_mm: [-20, -20, 20, 20] });
const library = (parts: LibraryPart[]): Library => ({ version: 1, tolerance: 0.005, warnings: [], parts });
const request = (id: string, quantity: number): NestRequest => ({ parts: [{ id, quantity,
  rotations: { kind: 'free' }, allow_mirror: false, priority: 1 }], sheets: [], spacing_mm: 1, edge_spacing_mm: 1, mode: 'all' });

test('only ordinary timed jobs can finish on a checked preview', () => {
  const sheet = { width_mm: 600, height_mm: 400, defects_mm: [], margins_mm: { left: 5, right: 5, bottom: 5, top: 5 } };
  const plain = { ...request('tag', 4), sheets: [sheet] };
  expect(canFinishOnPreview(plain, false)).toBe(true);
  expect(canFinishOnPreview({ ...plain, quick_start: true, placement_anchor: 'none' }, false)).toBe(true);
  expect(canFinishOnPreview(plain, true)).toBe(false);
  const zone = { outer: circle(4, 10), holes: [] };
  const special: Partial<NestRequest>[] = [
    { mode: 'fill_priority' }, { mode: 'fill_area' }, { common_line: {} }, { placement_anchor: 'bottom-right' },
    { lead_in: { kerf_mm: 1, length_mm: 2, style: 'line', outer_angle_degrees: 45, hole_angle_degrees: 45 } },
    { keep: { version: 1, units: 'mm', sheets: [], placements: [] } }, { cut_sheets: ['a'] },
    { sheets: [] }, { sheets: [sheet, sheet] }, { sheets: [{ ...sheet, use_first: true, count: 1 }] },
    { sheets: [{ ...sheet, defects_mm: [zone] }] }, { sheets: [{ ...sheet, outline_mm: [zone] }] },
  ];
  for (const fields of special) expect(canFinishOnPreview({ ...plain, ...fields }, false)).toBe(false);
});

test('complexity includes every component and hole, without counting unused parts or fallback polygons', () => {
  const frame = { outer: circle(1000, 10), holes: [circle(500, 2)] };
  const island = { outer: circle(500, 1).map(([x, y]): Point => [x + 15, y]), holes: [] };
  const lib = library([part('multi', { outer: circle(10_000, 20), holes: [] }, [frame, island]),
    part('unused', { outer: circle(10_000, 20), holes: [] })]);
  expect(workersFor(lib, request('multi', 200), 4)).toBe(4);
  expect(workersFor(lib, request('multi', 251), 4)).toBe(1);
  expect(workersFor(lib, request('multi', 251), 1)).toBe(1);
  expect(workersFor(lib, request('multi', 0), 4)).toBe(4);
});

test('simpler jobs retain their requested count and the existing high-quantity cap', () => {
  const lib = library([part('box', { outer: [[0, 0], [10, 0], [10, 10], [0, 10]], holes: [] })]);
  expect(workersFor(lib, request('box', 1000), 4)).toBe(4);
  expect(workersFor(lib, request('box', 2000), 4)).toBe(2);
  expect(workersFor(lib, request('box', 2000), 1)).toBe(1);
  expect(workersFor(lib, request('box', 1), 0)).toBe(1);
  expect(workersFor(lib, request('box', 1), Number.NaN)).toBe(1);
});

test('one copy with leads starts one search on plain stock and keeps an explicit choice', async ({ page }) => {
  await page.addInitScript(() => Object.defineProperty(navigator, 'hardwareConcurrency', { get: () => 8 }));
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'oval.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg width="90mm" height="50mm" viewBox="0 0 90 50"><ellipse cx="45" cy="25" rx="40" ry="20"/></svg>') });
  const quantity = page.getByLabel('Quantity of oval-1');
  await expect(quantity).toHaveValue('1');
  await page.getByText('Advanced', { exact: true }).click();
  const workers = page.getByLabel('Workers');
  await expect(workers).toHaveValue('4');
  await page.getByLabel('Lead-in allowances', { exact: true }).check();
  await expect(workers).toHaveValue('1');
  await quantity.fill('2');
  await expect(workers).toHaveValue('4');
  await workers.fill('2');
  await quantity.fill('1');
  await expect(workers).toHaveValue('2');
  expect(defaultWorkers(request('single', 1), 2)).toBe(2);
});

test('the actual app explains and launches one search worker for the curve-heavy job', async ({ page }) => {
  await page.addInitScript(() => Object.defineProperty(navigator, 'hardwareConcurrency', { get: () => 8 }));
  await page.goto('/');
  const svg = fileURLToPath(new URL('../../benchmarks/datasets/browser-curves/letters-gears-2000.svg', import.meta.url));
  await page.locator('.drop input[type=file]').setInputFiles(svg);
  const rows = page.locator('table.parts tbody tr');
  await expect(rows).toHaveCount(4);
  for (let i = 0; i < 4; i++) await rows.nth(i).locator('input[type=number]').first().fill('500');
  await page.getByText('Advanced', { exact: true }).click();
  await page.getByLabel('Workers', { exact: true }).fill('4');
  await expect(page.getByText('This drawing will use 1 worker to limit memory.', { exact: true })).toBeVisible();
  const spawned: string[] = [];
  page.on('worker', worker => spawned.push(worker.url()));
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect.poll(() => spawned.length).toBe(1);
  await page.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect.poll(() => page.workers().length).toBe(1); // Only the import utility remains.
  for (let i = 0; i < 4; i++) await rows.nth(i).locator('input[type=number]').first().fill('1');
  await expect(page.getByText(/This drawing will use .* to limit memory/)).toHaveCount(0);
  expect(spawned).toHaveLength(1);
});
