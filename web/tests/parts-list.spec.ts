import { expect, test, type Page } from '@playwright/test';
import { crc32 } from 'node:zlib';
import { boardsOf, emptyJob, layoutOf, openJob, projectOf, switchBoard } from '../src/job.js';
import type { Job } from '../src/job.js';
import { askedFor, freeName, isListFile, listName, listTitle, mostSets, quantitiesInNames, TYPED, withList, withoutList, withSets } from '../src/parts-list.js';
import type { ListReading } from '../src/parts-list.js';
import type { LibraryPart, ListedPart, NestResult, PartsList, RequestPart } from '../src/types.js';
import { nest } from './nest.js';

// Parts lists in the app: first what a list does to a job, whose reading the engine's own tests see to, then the window.

const shape = (id: string, source: string, width = 100, height = 50): LibraryPart => ({ id, source, area_mm2: width * height, holes: [],
  bounds_mm: [0, 0, width, height], polygon: { outer: [[0, 0], [width, 0], [width, height], [0, height]], holes: [] } });
const wanted = (id: string, quantity = 1): RequestPart => ({ id, quantity, rotations: { kind: 'list', degrees: [0, 90, 180, 270] }, allow_mirror: false, priority: 1 });
/** A job with a drawing for each of these ids. */
const job = (...ids: string[]): Job => {
  const empty = emptyJob();
  return { ...empty, library: ids.length ? { version: 1, tolerance: 0.005, warnings: [], parts: ids.map((id) => shape(id, `${id}.svg#path:1`)) } : null,
    request: { ...empty.request, parts: ids.map((id) => wanted(id)) } };
};
type Row = [id: string, quantity: number, grain?: ListedPart['grain']];
const LIST: PartsList = { name: 'order.csv', text: 'as read', unit_mm: 1 };
/** What the engine says of a list on this job: rows by material, or without one under ''. Ids that the job lacks get a rectangle. */
const reading = (on: Job, boards: Record<string, Row[]>, name = LIST.name): ListReading => {
  const rows = Object.values(boards).flat();
  const drawn = new Set(boardsOf(on).flatMap((b) => b.library?.parts ?? []).filter((p) => !p.source.startsWith(`${name}#`)).map((p) => p.id));
  const ids = [...new Set(rows.map(([id]) => id))];
  const part = ([id, quantity, grain = null]: Row): ListedPart => ({ id, quantity, grain });
  return { library: { version: 1, tolerance: 0.005, warnings: [], parts: ids.filter((id) => !drawn.has(id)).map((id, i) => shape(id, `${name}#rect-${i + 1}`)) },
    report: { columns: 'as told', added: ids.filter((id) => !drawn.has(id)), problems: [], beside: [], notes: [],
      parts: rows.map(part), boards: Object.keys(boards).some(Boolean) ? Object.entries(boards).map(([label, r]) => ({ label, parts: r.map(part) })) : [],
      unlisted: [...drawn].filter((id) => !ids.includes(id)) } };
};
const use = (on: Job, boards: Record<string, Row[]>, others = false, list = LIST) => withList(on, list, reading(on, boards, list.name), others);
const quantities = (j: Job) => boardsOf(j).map((b) => [b.label, ...b.request.parts.map((p) => `${p.quantity} ${p.id}`)].filter(Boolean).join(', '));
const byHand = (j: Job, id: string, change: Partial<RequestPart>): Job => (
  { ...j, request: { ...j.request, parts: j.request.parts.map((p) => (p.id === id ? { ...p, ...change } : p)) } });
/** A layout, as far as this needs one. */
const nested = (seed: number): NestResult => ({ layout: { version: 1, units: 'mm', sheets: [], placements: [] }, seed, seconds: 1,
  validation: { valid: true, violation_count: 0, violations: [], metrics: null }, repeatable: false, parts_in_holes: 0 });

test('a list sets quantities, adds its sizes, and leaves out what it does not name', () => {
  const one = use(job('a', 'b', 'c'), { '': [['c', 4], ['Shelf', 6], ['a', 2]] });
  // Drawings keep their places; new parts follow.
  expect(quantities(one)).toEqual(['2 a, 0 b, 4 c, 6 Shelf']);
  expect(one.library!.parts.map((p) => p.source)).toEqual(['a.svg#path:1', 'b.svg#path:1', 'c.svg#path:1', 'order.csv#rect-1']);
  expect(one.lists.map((l) => [l.name, [...askedFor(l)].sort()])).toEqual([['order.csv', ['Shelf', 'a', 'c']]]);
  expect(quantities(use(job('a', 'b'), { '': [['a', 2]] }, true))).toEqual(['2 a, 1 b']);
  // Without a drawing at all.
  expect(quantities(use(job(), { '': [['Shelf', 6]] }))).toEqual(['6 Shelf']);
});

test('a list that is used again changes what was changed in it, and nothing else', () => {
  const rows: Row[] = [['a', 2], ['Shelf', 6], ['Rail', 3]];
  const fixed = { kind: 'list', degrees: [0] } as const;
  let j = use(job('a', 'b'), { '': rows });
  j = byHand(byHand(byHand(j, 'a', { quantity: 5 }), 'Shelf', { quantity: 7, rotations: { ...fixed, degrees: [0] } }), 'b', { quantity: 1 });
  expect(quantities(use(j, { '': rows }))).toEqual(['5 a, 1 b, 7 Shelf, 3 Rail']);
  const next = use(j, { '': [['a', 2], ['Door', 1], ['Shelf', 8, 'length']] });
  expect(quantities(next)).toEqual(['5 a, 1 b, 8 Shelf, 1 Door']);
  expect(next.request.parts.find((p) => p.id === 'Shelf')!.rotations).toEqual(fixed);
  expect(quantities(use(next, { '': [['Shelf', 8]] }))).toEqual(['0 a, 1 b, 8 Shelf']);
  expect(next.lists).toHaveLength(1);
});

test('grain in a list turns parts to the grain of the first sheet, which runs along its longer side', () => {
  const turns = (width_mm: number, height_mm: number) => {
    const j = job('a');
    const on = { ...j, request: { ...j.request, sheets: [{ ...j.request.sheets[0], width_mm, height_mm }] } };
    return use(on, { '': [['a', 1, 'length'], ['Rail', 1, 'width'], ['Lid', 1]] }).request.parts.map((p) => p.rotations);
  };
  const list = (...degrees: number[]) => ({ kind: 'list', degrees });
  expect(turns(1220, 2440)).toEqual([list(90, 270), list(0, 180), list(0, 90, 180, 270)]);
  expect(turns(2440, 1220)).toEqual([list(0, 180), list(90, 270), list(0, 90, 180, 270)]);
});

test('parts of several materials get boards of their own', () => {
  const rows = { Birch: [['a', 2], ['Shelf', 1]] as Row[], '': [['b', 3], ['a', 1]] as Row[] };
  const two = use(job('a', 'b', 'c'), rows);
  expect(quantities(two)).toEqual(['Birch, 2 a, 0 c, 1 Shelf', 'No material, 3 b, 1 a']);
  expect([two.board, two.boards.map((b) => b.fresh)]).toEqual([{ label: 'Birch', at: 0 }, [true]]);
  expect(quantities(use(job('a', 'b', 'c'), rows, true))).toEqual(['Birch, 2 a, 1 Shelf', 'No material, 3 b, 1 a', 'Not on the list, 1 c']);

  // The layout of a board that the change leaves alone stays, and so does the board on screen.
  const to = (j: Job, label: string) => switchBoard(j, j.boards.find((b) => b.label === label)!);
  const both = to({ ...to({ ...two, result: nested(1) }, 'No material'), result: nested(2) }, 'Birch');
  const changed = use(both, { ...rows, '': [['b', 4], ['a', 1]] });
  expect(changed.board).toEqual({ label: 'Birch', at: 0 });
  expect(boardsOf(changed).map((b) => layoutOf(b).result?.seed)).toEqual([1, undefined]);
  expect(quantities(changed)).toEqual(['Birch, 2 a, 0 c, 1 Shelf', 'No material, 4 b, 1 a']);
  // A board without parts goes, and the last one is no longer called one.
  const plain = use(both, { '': [['a', 2], ['b', 4]] }, false);
  expect(quantities(plain)).toEqual(['2 a, 0 c, 4 b']);
  expect([plain.board, plain.boards]).toEqual([null, []]);
});

test('a list that is taken out takes its own parts along', () => {
  const j = use(job('a', 'b'), { '': [['a', 4], ['Shelf', 2]] });
  const without = withoutList(j, LIST.name);
  expect([quantities(without), without.lists, without.library!.parts.length]).toEqual([['4 a, 1 b'], [], 2]);
  const only = use(job(), { '': [['Shelf', 2]] });
  expect(withoutList(only, LIST.name)).toMatchObject({ library: null, lists: [], request: { parts: [] } });
  // Two lists do not take each other's parts for drawings to leave out.
  const typed = use(only, { '': [['Lid', 1]] }, true, { ...LIST, name: TYPED });
  expect(quantities(withoutList(typed, LIST.name))).toEqual(['1 Lid']);
});

test('sets multiply every quantity, and a list is for one set', () => {
  const j = byHand(use(job('a'), { '': [['a', 2], ['Shelf', 3]] }), 'a', { quantity: 5 });
  const four = withSets(j, 4);
  expect(quantities(four)).toEqual(['20 a, 12 Shelf']);
  // Two spare shelves stay two.
  expect(quantities(withSets(byHand(four, 'Shelf', { quantity: 14 }), 2))).toEqual(['10 a, 8 Shelf']);
  expect(quantities(use(four, { '': [['a', 2], ['Shelf', 5]] }))).toEqual(['20 a, 20 Shelf']);
  expect([mostSets(j), mostSets(four)]).toEqual([2000, 2000]);
  expect(quantities(withSets(use(j, { Birch: [['a', 2]], MDF: [['Shelf', 1]] }), 3))).toEqual(['Birch, 15 a', 'MDF, 3 Shelf']);
});

test('a number in the name of a drawing is a question while its parts have the default', () => {
  const j = job('bracket_x4', 'plate');
  const report = { layers: [], colors: [], unit: 'mm' };
  const imported: Job = { ...j, files: [{ name: 'bracket_x4.svg', text: '' }, { name: 'plate.svg', text: '' }],
    library: { ...j.library!, imports: [{ file: 'bracket_x4.svg', report, quantity_in_name: 4 }, { file: 'plate.svg', report }] as never } };
  expect(quantitiesInNames(imported)).toEqual([{ file: 'bracket_x4.svg', quantity: 4, ids: ['bracket_x4'] }]);
  expect(quantitiesInNames(byHand(imported, 'bracket_x4', { quantity: 2 }))).toEqual([]);
  expect(quantitiesInNames({ ...imported, choices: { 'bracket_x4.svg': { ignoreQuantity: true } } })).toEqual([]);
  expect(quantitiesInNames(use(imported, { '': [['bracket_x4', 1]] }))).toEqual([]);
});

test('lists and sets are saved with the project', () => {
  const j = withSets(use(job('a'), { '': [['a', 2], ['Shelf', 3]] }), 4);
  const back = openJob(emptyJob(), JSON.parse(JSON.stringify(projectOf(j))));
  expect([back.sets, back.lists, quantities(back)]).toEqual([4, j.lists, ['8 a, 12 Shelf']]);
  expect(Object.keys(projectOf(job('a')))).not.toEqual(expect.arrayContaining(['sets']));
  expect(openJob(emptyJob(), projectOf(job('a')))).toMatchObject({ sets: 1, lists: [] });
});

test('lists are told from drawings, and from each other', () => {
  expect(['a.csv', 'A.XLSX', 'b.ods', 'typed.txt', 'part.svg', 'part.dxf', 'csv'].filter(isListFile)).toEqual(['a.csv', 'A.XLSX', 'b.ods', 'typed.txt']);
  expect([listName('job.xlsx', 'Birch', ['Birch', 'MDF']), listName('job.xlsx', 'Birch', ['Birch']), listName('no #4.csv', null, [])])
    .toEqual(['job (Birch).xlsx', 'job.xlsx', 'no  4.csv']);
  expect([freeName([]), freeName(['pasted.txt']), freeName(['pasted.txt', 'a.csv'])]).toEqual(['pasted.txt', 'pasted 2.txt', 'pasted 2.txt']);
  expect([TYPED, 'pasted 2.txt', 'a.csv'].map(listTitle)).toEqual(['Typed sizes', 'Pasted rows 2', 'a.csv']);
});

// ---- In the app ----

const drawing = (width: number, height: number) => Buffer.from(
  `<svg xmlns="http://www.w3.org/2000/svg" width="${width}mm" height="${height}mm" viewBox="0 0 ${width} ${height}"><path d="M0 0h${width}v${height}h${-width}z"/></svg>`);
const svg = (name: string, width: number, height: number) => ({ name, mimeType: 'image/svg+xml', buffer: drawing(width, height) });
const csv = (name: string, text: string) => ({ name, mimeType: 'text/csv', buffer: Buffer.from(text) });
const drop = (page: Page) => page.locator('.drop input[type=file]');
const rows = (page: Page) => page.locator('table.parts tbody tr');
const quantity = (page: Page, id: string) => page.getByLabel(`Quantity of ${id}`, { exact: true });
const box = (page: Page) => page.getByLabel('The parts, one on each line');

/** A ZIP with these files, stored without compression. */
function zip(files: Record<string, string>): Buffer {
  const parts: Buffer[] = [];
  const index: Buffer[] = [];
  let at = 0;
  for (const [name, text] of Object.entries(files)) {
    const data = Buffer.from(text);
    const head = Buffer.alloc(26);
    head.writeUInt16LE(20, 0);
    head.writeUInt32LE(crc32(data), 10);
    head.writeUInt32LE(data.length, 14);
    head.writeUInt32LE(data.length, 18);
    head.writeUInt16LE(name.length, 22);
    const entry = Buffer.alloc(16);
    entry.writeUInt32LE(at, 12);
    index.push(Buffer.from('PK\x01\x02\x14\x00'), head, entry.subarray(2), Buffer.from(name));
    parts.push(Buffer.from('PK\x03\x04'), head, Buffer.from(name), data);
    at += 4 + 26 + name.length + data.length;
  }
  const end = Buffer.alloc(22);
  end.write('PK\x05\x06');
  end.writeUInt16LE(Object.keys(files).length, 8);
  end.writeUInt16LE(Object.keys(files).length, 10);
  end.writeUInt32LE(Buffer.concat(index).length, 12);
  end.writeUInt32LE(at, 16);
  return Buffer.concat([...parts, ...index, end]);
}
/** An Excel workbook with these sheets. */
function workbook(sheets: Record<string, (string | number)[][]>): Buffer {
  const names = Object.keys(sheets);
  const cell = (v: string | number) => (typeof v === 'number' ? `<c><v>${v}</v></c>` : `<c t="inlineStr"><is><t>${v}</t></is></c>`);
  const main = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main';
  const relations = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
  const related = (type: string, ...targets: string[]) => `<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">${
    targets.map((target, i) => `<Relationship Id="rId${i + 1}" Type="${relations}/${type}" Target="${target}"/>`).join('')}</Relationships>`;
  return zip({
    '_rels/.rels': related('officeDocument', 'xl/workbook.xml'),
    'xl/workbook.xml': `<workbook xmlns="${main}" xmlns:r="${relations}"><sheets>${names.map((n, i) => (
      `<sheet name="${n}" sheetId="${i + 1}" r:id="rId${i + 1}"/>`)).join('')}</sheets></workbook>`,
    'xl/_rels/workbook.xml.rels': related('worksheet', ...names.map((_, i) => `worksheets/sheet${i + 1}.xml`)),
    ...Object.fromEntries(names.map((n, i) => [`xl/worksheets/sheet${i + 1}.xml`,
      `<worksheet xmlns="${main}"><sheetData>${sheets[n].map((r) => `<row>${r.map(cell).join('')}</row>`).join('')}</sheetData></worksheet>`])),
  });
}
/** Drop files on whatever is in front. */
async function dropOn(page: Page, target: string, ...files: { name: string; buffer: Buffer }[]) {
  const data = await page.evaluateHandle((list) => {
    const transfer = new DataTransfer();
    for (const { name, text } of list) transfer.items.add(new File([text], name));
    return transfer;
  }, files.map(({ name, buffer }) => ({ name, text: buffer.toString() })));
  await page.locator(target).dispatchEvent('drop', { dataTransfer: data });
}

test('typed sizes become parts, and can be changed', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Type sizes or paste a list…' }).click();
  const list = page.getByRole('dialog');
  await expect(box(page)).toBeFocused();
  await expect(list.getByRole('button', { name: 'Use these parts' })).toBeDisabled();
  await page.keyboard.type('Shelf 300x120 x4\nDoor 200 x 150\nlid 20');
  await expect(list).toContainText('2 parts, 5 pieces.');
  await expect(list.getByRole('alert')).toContainText('Line 3 (lid 20): no part is called "lid", and the row has no size');
  await page.keyboard.press('Shift+Home');
  await page.keyboard.type('Ø50 x20');
  await expect(list.getByRole('alert')).toHaveCount(0);
  await expect(list.locator('.list-parts tbody tr')).toHaveText(['Shelf300 × 120 mm4', 'Door200 × 150 mm1', '⌀5050 × 50 mm20']);
  await list.getByRole('button', { name: 'Use these parts' }).click();
  await expect(list).toHaveCount(0);
  await expect(rows(page)).toHaveCount(3);
  await expect(quantity(page, 'Shelf')).toHaveValue('4');
  await nest(page);

  // By hand, and then in the list: each keeps what the other did not change.
  await quantity(page, 'Door').fill('2');
  await page.getByRole('button', { name: 'Change Typed sizes' }).click();
  await expect(list).toContainText('3 parts, 25 pieces.');
  await box(page).fill('Shelf 300x120 x5\nDoor 200 x 150');
  await expect(list).toContainText('2 parts, 6 pieces.');
  await list.getByRole('button', { name: 'Update the parts' }).click();
  await expect(rows(page)).toHaveCount(2);
  await expect(quantity(page, 'Shelf')).toHaveValue('5');
  await expect(quantity(page, 'Door')).toHaveValue('2');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(rows(page)).toHaveCount(3);
  await expect(quantity(page, 'Shelf')).toHaveValue('4');

  // What is typed and not used is still there after Close, and nothing has changed.
  await page.getByRole('button', { name: 'Change Typed sizes' }).click();
  await expect(box(page)).toHaveValue('Shelf 300x120 x4\nDoor 200 x 150\nØ50 x20');
  await box(page).press('Control+End');
  await page.keyboard.type('\nRail 400x30');
  await page.keyboard.press('Escape');
  await expect(list).toHaveCount(0);
  await expect(page.locator('.lists')).toContainText('Typed sizes: 3 parts, changed since');
  await page.getByRole('button', { name: 'Change Typed sizes' }).click();
  await expect(box(page)).toHaveValue(/Rail 400x30$/);
  await list.getByRole('button', { name: 'Take this list and its parts out' }).click();
  await expect(rows(page)).toHaveCount(0);
  await expect(page.locator('.lists p')).toHaveCount(0);
});

test('a list sets the quantities of the drawings it names, whichever comes first', async ({ page }) => {
  await page.goto('/');
  await drop(page).setInputFiles([svg('left.svg', 90, 60), svg('right.svg', 80, 60), svg('spare.svg', 30, 20),
    csv('Order 7.csv', 'File name;Qty;Remark\nleft.svg;3;\nright.svg;2;bend\nlid.svg;4;\n')]);
  const list = page.getByRole('dialog', { name: 'Parts list: Order 7.csv' });
  await expect(list).toContainText('2 parts, 5 pieces.');
  await expect(list).toContainText('Read as name from "File name", quantity from "Qty".');
  await expect(list).toContainText('Not used: Remark.');
  await expect(list.getByRole('alert')).toContainText('Line 4 (lid.svg, 4): no part is called "lid.svg"');
  await expect(list.getByLabel('Also cut the drawing that the list does not name: spare')).not.toBeChecked();

  // The missing drawing can be dropped on the window; a file that is not a drawing says so there.
  await dropOn(page, '.list-dialog', { name: 'broken.svg', buffer: Buffer.from('<svg') });
  await expect(list.getByRole('alert').first()).toContainText('broken.svg was not opened.');
  await dropOn(page, '.list-dialog', svg('lid.svg', 40, 40));
  await expect(list).toContainText('3 parts, 9 pieces.');
  await expect(list.getByRole('alert')).toHaveCount(0);
  await list.getByRole('button', { name: 'Use these parts' }).click();
  await expect(rows(page)).toHaveCount(4);
  for (const [id, n] of [['left-1', '3'], ['right-1', '2'], ['lid-1', '4'], ['spare-1', '0']]) await expect(quantity(page, id)).toHaveValue(n);
  await expect(page.getByText('9 parts ready.')).toBeVisible();
  await expect(rows(page).filter({ hasText: 'spare' })).toContainText('not cut');
  await nest(page);
  await expect(page.locator('.summary')).toContainText('valid');

  // Used before its drawings were there, a list comes back when they are.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await drop(page).setInputFiles(csv('two.csv', 'name,qty,length,width\nleft,3,,\nBase,1,200,100\n'));
  await page.getByRole('dialog').getByRole('button', { name: 'Use these parts' }).click();
  await expect(page.locator('.lists')).toContainText('two.csv: 1 part, 1 row not used');
  await drop(page).setInputFiles(svg('left.svg', 90, 60));
  await expect(page.getByRole('dialog')).toContainText('2 parts, 4 pieces.');
  await page.getByRole('button', { name: 'Update the parts' }).click();
  await expect(quantity(page, 'left-1')).toHaveValue('3');
  await expect(page.locator('.lists')).toContainText('two.csv: 2 parts Change');
});

test('a workbook with two materials becomes two boards, and has several sheets to choose from', async ({ page }) => {
  await page.goto('/');
  await drop(page).setInputFiles({ name: 'Meyer.xlsx', mimeType: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet', buffer: workbook({
    Notes: [['Deliver on Friday']],
    Carcass: [['Part', 'Length', 'Width', 'Qty', 'Material'], ['Side', 300, 200, 4, 'Birch'], ['Back', 280, 180, 1, 'MDF']],
    Drawers: [['Part', 'Length', 'Width', 'Qty'], ['Front', 250, 90, 3]] }) });
  const list = page.getByRole('dialog');
  await expect(list).toContainText('2 parts, 5 pieces. 2 materials, each with a tab and sheets of its own.');
  await list.getByLabel('Sheet of the workbook').selectOption('Drawers');
  await expect(list).toContainText('1 part, 3 pieces.');
  await expect(list.getByRole('heading')).toHaveText('Parts list: Meyer (Drawers).xlsx');
  await list.getByLabel('Sheet of the workbook').selectOption('Carcass');
  await list.getByRole('button', { name: 'Use these parts' }).click();
  await expect(page.locator('.lists p')).toHaveText(['Meyer (Carcass).xlsx: 2 parts Change']);
  await expect(page.getByRole('button', { name: /^Birch/ })).toBeVisible();
  await expect(rows(page)).toHaveCount(1);

  // Everything three times, on both boards.
  const sets = page.getByLabel('Sets');
  await sets.fill('3');
  await sets.press('Enter');
  await expect(quantity(page, 'Side')).toHaveValue('12');
  await page.getByRole('button', { name: /^MDF/ }).click();
  await expect(quantity(page, 'Back')).toHaveValue('3');
  // Back to the other board, and then to one set.
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(quantity(page, 'Side')).toHaveValue('12');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(sets).toHaveValue('1');
  await expect(quantity(page, 'Side')).toHaveValue('4');
});

test('cells pasted on the page open the window, and other text does not', async ({ page, browserName }) => {
  test.skip(browserName === 'firefox', 'Firefox gives listeners an empty copy of a paste event made by a script');
  await page.goto('/');
  const paste = (text: string) => page.evaluate((text) => {
    const data = new DataTransfer();
    data.setData('text/plain', text);
    document.body.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }));
  }, text);
  await paste('Two notes about 2026\nand no parts');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await paste('Part\tLength\tWidth\tQty\r\nSide\t300\t200\t4\r\n');
  await expect(page.getByRole('dialog', { name: 'Parts list: Pasted rows' })).toContainText('1 part, 4 pieces.');
});

test('a quantity in the name of a file is offered', async ({ page }) => {
  await page.goto('/');
  await drop(page).setInputFiles([svg('bracket_x4.svg', 60, 40), svg('plate 3 pcs.svg', 90, 40), svg('rail-20x30.svg', 90, 30)]);
  const question = page.getByRole('group', { name: 'Quantities in file names' });
  await expect(question).toContainText('The names of 2 files say how many to cut: bracket_x4.svg (4), plate 3 pcs.svg (3).');
  await expect(quantity(page, 'bracket_x4-1')).toHaveValue('1');
  await question.getByRole('button', { name: 'Cut that many' }).click();
  await expect(question).toHaveCount(0);
  await expect(quantity(page, 'bracket_x4-1')).toHaveValue('4');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await question.getByRole('button', { name: 'No, one of each' }).click();
  await expect(question).toHaveCount(0);
  await expect(quantity(page, 'bracket_x4-1')).toHaveValue('1');
});
