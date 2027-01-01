import { test, expect } from '@playwright/test';
import { csv, parseOrder } from '../src/order-csv.js';
import { makeZip } from './make-zip.js';
import { drawings, jobFiles, type Point, type Stage } from '../workshop/sample.js';
import { checkCuttingZip, MAX_BYTES } from '../workshop/review.js';
import { elapsed, explainGrade, grade, resultText, time } from '../workshop/timing.js';

// Independent synthetic sheets. Deliberately change the starting corner,
// direction and angle rather than relying on the order of exported vertices.
const items = (stage: Stage) => drawings.flatMap(d => Array.from({ length: d[stage] }, () => d.points));
function sheet(parts: Point[][], id = 0) {
  const name = `sheets/job-sheet-${id}`;
  const pathsSvg: string[] = [];
  const paths = parts.flatMap((p, i) => {
    const x = 8 + i % 6 * 98, y = 8 + Math.floor(i / 6) * 43;
    const coords = [...p].reverse().map(([u, v]) => `${x + u} ${400 - y - v}`);
    pathsSvg.push(`<path d="M ${coords.join(' L ')} Z"/>`);
    return [0, 'LWPOLYLINE', 8, 'CUT', 90, p.length, 70, 1,
      ...p.flatMap(([u, v]) => [10, u + x, 20, v + y, 42, 0])];
  });
  const data = [0, 'SECTION', 2, 'HEADER', 9, '$INSUNITS', 70, 4, 0, 'ENDSEC',
    0, 'SECTION', 2, 'ENTITIES', ...paths, 0, 'ENDSEC', 0, 'EOF', ''].join('\r\n');
  const svg = `<svg width="600mm" height="400mm" viewBox="0 0 600 400"><g id="CUT">${pathsSvg.reverse().join('')}</g></svg>`;
  return [{ name: name + '.dxf', data }, { name: name + '.svg', data: svg }];
}

test('the USB kit contains one order per folder and 20 unambiguous designs', () => {
  const files = jobFiles();
  expect(files.size).toBe(22);
  expect([...files.keys()].filter(name => name.startsWith('Job/') && name.endsWith('.dxf'))).toHaveLength(20);
  for (const [name, revision] of [['Job/order.csv', false], ['Revision/revised-order.csv', true]] as const) {
    const rows = parseOrder(files.get(name)!);
    expect(rows).toHaveLength(20);
    expect(rows.reduce((n, r) => n + Number(r.quantity), 0)).toBe(revision ? 55 : 50);
    for (const d of drawings) {
      const dxf = files.get('Job/' + d.name)!;
      expect(dxf).toContain('$ACADVER\r\n1\r\nAC1021');
      expect(dxf).toContain('LWPOLYLINE');
      expect(dxf).toContain('AcDbPolyline');
      expect(rows.find(r => r.name === d.name)?.quantity).toBe(String(d.first + (revision ? d.revision : 0)));
    }
  }
});

test('match by contour across sheets and orientations, including reversed and cyclic paths', async () => {
  const pieces = items('first');
  const p = pieces[4];
  pieces[4] = [...p.slice(2), ...p.slice(0, 2)].reverse().map(([x, y]) => [y, 41 - x]);
  const output = checkCuttingZip(await makeZip([...sheet(pieces.slice(0, 6)), ...sheet(pieces.slice(6), 1)]), 'first');
  expect(output).toEqual({ counts: drawings.map(d => d.first), differences: 0, pieces: 50,
    sheets: ['sheet-0', 'sheet-1'], linked: false });
  expect(checkCuttingZip(await makeZip(sheet(items('revision'), 2)), 'revision', output.sheets)).toMatchObject({
    counts: drawings.map(d => d.revision), differences: 0, pieces: 5,
  });
  const again = await makeZip(sheet(items('revision'), 1));
  expect(() => checkCuttingZip(again, 'revision', output.sheets)).toThrow('first batch');
  pieces[0] = pieces[10];
  expect(checkCuttingZip(await makeZip(sheet(pieces)), 'first')).toMatchObject({ pieces: 50, differences: 2 });
});

test('a correct total cannot hide an altered contour, overlap, narrow gap or edge violation', async () => {
  const pieces = items('first');
  const check = async () => checkCuttingZip(await makeZip(sheet(pieces)), 'first');
  expect((await check()).differences).toBe(0);
  const rectangle = pieces[0];
  for (const offset of [-98, -59.5]) {
    pieces[1] = rectangle.map(([x, y]) => [x + offset, y]);
    await expect(check()).rejects.toThrow('spacing');
  }
  pieces[1] = rectangle.map(([x, y]) => [x - 59, y]);
  expect((await check()).differences).toBe(0);
  pieces[0] = rectangle.map(([x, y]) => [x - 2.02, y]);
  await expect(check()).rejects.toThrow('edge');
  pieces[0] = rectangle.map(([x, y]) => [x * 0.98, y]);
  await expect(check()).rejects.toThrow('outline differs');
});

test('reject damaged downloads, project archives, wrong units and unpaired or duplicated sheets', async () => {
  const [dxf, svg] = sheet(items('revision'));
  const check = async (...files: (typeof dxf)[]) => checkCuttingZip(await makeZip(files), 'revision');
  await expect(check({ name: 'project.json', data: '{}' }, dxf, svg)).rejects.toThrow('editable project');
  await expect(check(dxf)).rejects.toThrow('600');
  await expect(check(dxf, { ...svg, data: svg.data.replace('600mm', '610mm') })).rejects.toThrow('600');
  await expect(check(dxf, { ...svg, data: svg.data.replace('M ', 'M 12 34 L ') })).rejects.toThrow('cuts differ');
  await expect(check(dxf, { ...svg, data: svg.data.replace(/<path [^>]+>/, '') })).rejects.toThrow('cuts differ');
  await expect(check(dxf, svg, { ...svg, name: 'sheets/extra-sheet-1.svg' })).rejects.toThrow('unknown');
  await expect(check(dxf, svg, ...[dxf, svg].map(f => ({ ...f, name: f.name.replace('job-', 'other-') })))).rejects.toThrow('duplicate');
  await expect(check({ ...dxf, data: dxf.data.replace('70\r\n4', '70\r\n1') }, svg)).rejects.toThrow('millimetres');
  await expect(check({ ...dxf, data: dxf.data.replace('42\r\n0', '42\r\n1') }, svg)).rejects.toThrow('closed cut');
  await expect(check({ ...dxf, data: dxf.data.replace('90\r\n6', '90\r\n3') }, svg)).rejects.toThrow('outline differs');
  const archive = await makeZip([dxf, svg]);
  archive[100] ^= 1;
  expect(() => checkCuttingZip(archive, 'revision')).toThrow('damaged');
  expect(() => checkCuttingZip(new Uint8Array(MAX_BYTES + 1), 'first')).toThrow('too large');
});

test('validate the sorting list and previous cut counts independently from the new cutting geometry', async () => {
  const files = sheet(items('revision'), 1);
  const order = { name: 'order-check.csv', data: csv([
    ['filename', 'ordered', 'entered', 'cut', 'to_cut', 'on_new_sheets', 'unplaced', 'issue'],
    ...drawings.map(d => [d.name, d.first + d.revision, d.first + d.revision, d.first, d.revision, d.revision, 0, '']),
  ]) };
  const list = { name: 'cutting-list.csv', data: csv([
    ['filename', 'on_sheet', 'sheet', 'batch', 'width_mm', 'height_mm'],
    ...drawings.filter(d => d.revision).map(d => [d.name, d.revision, 'sheet-1', 'complete', 600, 400]),
  ]) };
  const check = async () => checkCuttingZip(await makeZip(files), 'revision', ['sheet-0']);
  files.push(order);
  await expect(check()).rejects.toThrow('sorting list');
  files.push(list);
  expect((await check()).linked).toBe(true);
  const good = list.data;
  list.data = good.replace('sheet-1', 'sheet-0');
  await expect(check()).rejects.toThrow('sorting list');
  list.data = good.replace('2,sheet-1', '3,sheet-1');
  await expect(check()).rejects.toThrow('sorting list');
  list.data = good;
  order.data = order.data.replace('4,4,2,2,2', '4,4,1,2,2');
  await expect(check()).rejects.toThrow('sorting list');
});

test('timing uses the original download, rejecting old files, future times and changes to the clock', () => {
  const start = { wall: 30_000, monotonic: 500 };
  const end = { wall: 430_000, monotonic: 400_500 };
  expect(elapsed(start, 329_999, end)).toBe(299_999);
  for (const modified of [10_000, 30_000, 435_000, NaN]) expect(elapsed(start, modified, end)).toBeNull();
  expect(elapsed(start, 320_000, { ...end, monotonic: 397_500 })).toBeNull();
  expect(time(299_999)).toBe('4:59');
  expect(time(300_000)).toBe('5:00');
});

test('only a correct first submission under five minutes by an unassisted operator meets the target', async () => {
  const outcome = checkCuttingZip(await makeZip(sheet(items('first'))), 'first');
  const first = { outcome, checks: 1, elapsedMs: 299_999 };
  expect(grade(first, 'operator', 'alone')).toBe('Target met');
  expect(grade(first, 'automated', 'alone')).toBe('Unscored');
  expect(grade(first, 'practice', 'alone')).toBe('Unscored');
  expect(grade(first, 'operator', '')).toBe('Unscored');
  expect(grade({ ...first, elapsedMs: null }, 'operator', 'alone')).toBe('Timing unavailable');
  expect(grade(first, 'operator', 'assisted')).toBe('Target missed');
  for (const attempt of [{ ...first, elapsedMs: 300_000 }, { ...first, checks: 2 },
    { ...first, outcome: { ...outcome, differences: 2 } }, { checks: 0, elapsedMs: null }]) {
    expect(grade(attempt, 'operator', 'alone')).toBe('Target missed');
  }
});

test('a corrected download still explains the first submission and help received', async () => {
  const firstCheck = { elapsedMs: 20_000, problem: 'unverified file', issue: 'project' } as const;
  const outcome = checkCuttingZip(await makeZip(sheet(items('first'))), 'first');
  const corrected = { firstCheck, checks: 2, elapsedMs: 26_000, outcome };
  expect(grade(corrected, 'operator', 'alone')).toBe('Target missed');
  expect(explainGrade(corrected, 'operator', 'assisted')).toContain('retry cannot replace it. Help was needed');
  expect(resultText(firstCheck)).toContain('Editable project');
  expect(resultText(corrected)).toContain('50 pieces');
  expect(explainGrade(corrected, 'practice', 'alone')).toContain('Only first attempts');
  expect(explainGrade({ checks: 1, elapsedMs: null, outcome }, 'operator', 'alone')).toContain('could not be confirmed');
});
