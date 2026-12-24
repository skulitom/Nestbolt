import { expect, test } from '@playwright/test';
import { guessedSize, longestSide, scaleTo } from '../src/drawing-size.js';
import { plainReason } from '../src/import-failures.js';
import type { ImportReport } from '../src/types.js';

// What the app makes of the engine's import reports, without a browser.
const report = (units: Partial<NonNullable<ImportReport['units']>>, rest: Partial<ImportReport> = {}): ImportReport => ({
  silent_join_mm: 0.005, close_gaps_mm: null, closed_gaps: [], open_contours: [], ...rest,
  units: { declared: false, mm_per_unit: 25.4 / 96, largest_dimension_in_drawing_units: 120, possible_inches: false, ...units },
});

test('a guessed size comes with every reading that is worth asking about', () => {
  const asked = guessedSize('box.svg', report({ other_mm_per_unit: [1, 25.4 / 72] }))!;
  expect(asked.mm).toBeCloseTo(31.75);
  expect(asked.others.map(({ mm }) => Math.round(mm * 100) / 100)).toEqual([120, 42.33]);
  // Reports in projects saved by older versions have the one other reading.
  expect(guessedSize('box.svg', report({}))!.others).toHaveLength(1);
  // A stated size, a chosen unit and a factor all settle it.
  expect(guessedSize('box.svg', report({ declared: true }))).toBeNull();
  expect(guessedSize('box.svg', report({}), { svgUnitMm: 1 })).toBeNull();
  expect(guessedSize('box.svg', report({}, { scale: 2 }))).toBeNull();
});

test('the true length of the longest part gives the factor for a drawing', () => {
  const parts: { bounds_mm: [number, number, number, number] }[] = [{ bounds_mm: [0, 0, 60, 30] }, { bounds_mm: [10, -5, 20, 75] }];
  expect(longestSide(parts)).toBe(80);
  expect(scaleTo(parts, {}, 2032)).toBeCloseTo(25.4);
  // A drawing that already has a factor keeps it below the new one.
  expect(scaleTo(parts, { scale: 2 }, 40)).toBe(1);
  expect(scaleTo([], {}, 100)).toBeNull();
  expect(scaleTo(parts, {}, 0)).toBeNull();
});

test('an outline that is not closed is explained by its own gap, or by the layer it is on', () => {
  // As the engine says it.
  const open = (file: string, rest: string) => ({ file, message: `cannot import ${file}: ${rest}` });
  const gap = open('open.dxf', '1 selected contour(s) remain open; no partial library was created. 0:LINE: open path from (80.000000, 10.400000) to (80.000000, 10.000000); end gap 0.400000 mm; enable Close gaps up to 0.400000 mm. If these are score or construction paths, exclude their layer/colour and import again. They are on "0": if that is not cut, choose the layers to cut: "Plate"');
  expect(plainReason(gap, 'mm')).toBe('An outline is not closed. It is near 80, 10.4 mm. The gap is 0.4 mm or less.');
  const joined = 'join these endpoints in the source drawing (automatic repair is limited to 1 mm)';
  const measures = open('dim.dxf', `2 selected contour(s) remain open; no partial library was created. Measures:LINE: open path from (150.000000, 0.000000) to (150.000000, 90.000000); end gap 90.000000 mm; ${joined}; Measures:LINE: open path from (0.000000, -10.000000) to (140.000000, -10.000000); end gap 140.000000 mm; ${joined}. If these are score or construction paths, exclude their layer/colour and import again. They are on "Measures": if that is not cut, choose the layers to cut: "Plate"`);
  expect(plainReason(measures, 'mm')).toBe('2 lines on “Measures” do not close. The first is near 150, 0 mm. If they are not cut, as dimensions are not, leave out “Measures” below “Layers and colours”. Otherwise join them in the drawing: gaps of up to 1 mm can be closed here.');
});
