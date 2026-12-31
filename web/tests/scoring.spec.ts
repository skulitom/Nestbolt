import { expect, test } from '@playwright/test';
import { bestCheckedResult, betterResult, missingCopies, replacesShown, withoutRoom } from '../src/scoring.js';
import type { Layout, Library, Mode, NestRequest, NestResult } from '../src/types.js';

/** `placed` holds the copies of each priority, the highest first. */
const result = (area: number, placed: number[], material: number, sheets = 1): NestResult => ({
  layout: { version: 1, units: 'mm', sheets: [], placements: [] }, seed: 0, seconds: 1, repeatable: true, parts_in_holes: 0,
  validation: { valid: true, violation_count: 0, violations: [], metrics: { sheets_used: sheets, placed_parts: 1, requested_parts: 2,
    normalized_material: material / 100, utilization: area / material, material_area: material, placed_area: area, placed_priority: 0,
    placed_by_priority: placed.map((n, i) => ({ priority: 10 - i, placed: n, requested: 9 })) } },
});

test('a checked winner stays available but replay needs every worker to finish', () => {
  const good = result(40, [1], 60);
  const other = result(40, [1], 90);
  const ok = (value: NestResult): PromiseFulfilledResult<NestResult> => ({ status: 'fulfilled', value });
  const failed = { status: 'rejected', reason: new Error('out of time') } as const;
  expect(bestCheckedResult([ok(other), ok(good)], 'all')).toBe(good);
  for (const incomplete of [failed, ok({ ...other, repeatable: false }),
    ok({ ...other, validation: { ...other.validation, valid: false } })]) {
    expect(bestCheckedResult([ok(good), incomplete], 'all')).toEqual({ ...good, repeatable: false });
  }
  expect(good.repeatable).toBe(true);
  expect(() => bestCheckedResult([failed], 'all')).toThrow('out of time');
});

test('portfolio uses the native area and priority objectives with material as the tie breaker', () => {
  const small = result(50, [1, 0], 70), large = result(72, [0, 9], 100);
  expect(betterResult(large, small, 'fill_area')).toBe(true);
  expect(betterResult(large, small, 'fill_priority')).toBe(false);
  expect(betterResult(small, large, 'all')).toBe(true);
  expect(betterResult(result(72, [1, 0], 100), small, 'fill_priority')).toBe(true);
  expect(betterResult(result(50, [1, 0], 60), small, 'fill_area')).toBe(true);
  expect(betterResult(result(50, [1, 0], 60), small, 'fill_priority')).toBe(true);
  expect(betterResult(result(40, [1, 1], 90), small, 'fill_priority')).toBe(true);
  expect(betterResult(result(50, [1, 0], 60, 2), small, 'all')).toBe(false);
});

test('a running search shows the layout with more placed, although it uses more material', () => {
  const library = { parts: [{ id: 'big', area_mm2: 100 }, { id: 'small', area_mm2: 30.1 }] } as unknown as Library;
  const request = (mode: Mode) => ({ mode, parts: [{ id: 'big', priority: 1 }, { id: 'small', priority: 5 }] }) as unknown as NestRequest;
  const shown = (ids: string[], material: number) => ({ material, layout: { version: 1, units: 'mm', sheets: [],
    placements: ids.map((part_id, copy_index) => ({ part_id, copy_index, sheet_id: 's', transform: { translation: [0, 0], rotation_radians: 0, mirrored: false } })) } as Layout });
  const two = shown(['big', 'big'], 0.948), three = shown(['big', 'big', 'big'], 0.965);
  expect(replacesShown(three, two, library, request('fill_area'))).toBe(true);
  expect(replacesShown(two, three, library, request('fill_area'))).toBe(false);
  // Priority first: three small parts outrank three big ones.
  const small = shown(['small', 'small', 'small'], 0.5);
  expect(replacesShown(small, three, library, request('fill_priority'))).toBe(true);
  expect(replacesShown(small, three, library, request('fill_area'))).toBe(false);
  // However many big ones there are.
  const many = shown(Array(40).fill('big'), 0.99), one = shown(['small'], 0.1);
  expect(replacesShown(one, many, library, request('fill_priority'))).toBe(true);
  expect(replacesShown(many, one, library, request('fill_priority'))).toBe(false);
  expect(replacesShown(shown(['small', 'big'], 0.2), one, library, request('fill_priority'))).toBe(true);
  // The same copies in another order: less material wins, more does not.
  const mixed = shown(['big', 'small', 'small', 'small'], 0.9), reordered = shown(['small', 'small', 'big', 'small'], 0.8);
  expect(replacesShown(reordered, mixed, library, request('fill_area'))).toBe(true);
  expect(replacesShown(mixed, reordered, library, request('fill_area'))).toBe(false);
  // With every part to be placed: around locked parts an early layout can lack copies, and it uses less material.
  expect(replacesShown(three, two, library, request('all'))).toBe(true);
  expect(replacesShown(two, three, library, request('all'))).toBe(false);
  // The same copies: material decides, as before.
  expect(replacesShown(reordered, mixed, library, request('all'))).toBe(true);
  expect(replacesShown(mixed, reordered, library, request('all'))).toBe(false);
});

test('a fill by priority names the parts without room, not the ones that only fill the rest', () => {
  const layout = { version: 1, units: 'mm', sheets: [], placements: [{ part_id: 'a' }, { part_id: 'c' }] } as unknown as Layout;
  const request = (mode: Mode, a: number, b: number, c: number) => ({ mode, parts: [{ id: 'a', quantity: 3, priority: a },
    { id: 'b', quantity: 1, priority: b }, { id: 'c', quantity: 9, priority: c }] }) as unknown as NestRequest;
  expect(withoutRoom(layout, request('fill_priority', 10, 5, 1))).toEqual([{ id: 'a', quantity: 3, missing: 2 }, { id: 'b', quantity: 1, missing: 1 }]);
  expect(withoutRoom(layout, request('fill_priority', 1, 1, 1))).toEqual([]);
  expect(withoutRoom(layout, request('fill_area', 10, 5, 1))).toEqual([]);
});

test('a layout lacks parts only when every part is to be placed', () => {
  const layout = { version: 1, units: 'mm', sheets: [], placements: [{ part_id: 'a' }, { part_id: 'a' }, { part_id: 'b' }] } as unknown as Layout;
  const request = (mode: Mode, a: number, b: number) => ({ mode, parts: [{ id: 'a', quantity: a }, { id: 'b', quantity: b }] }) as unknown as NestRequest;
  expect(missingCopies(layout, request('all', 2, 1))).toBe(0);
  expect(missingCopies(layout, request('all', 4, 3))).toBe(4);
  expect(missingCopies(layout, request('fill_area', 4, 3))).toBe(0);
  expect(missingCopies(layout, request('fill_priority', 4, 3))).toBe(0);
});
