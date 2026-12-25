import { expect, test, type Page } from '@playwright/test';
import { fileURLToPath } from 'node:url';
import { hasCells, listFor } from '../src/drafts.js';
import type { Book, Draft } from '../src/drafts.js';
import { csv, dropOn, svg, workbook } from './list-files.js';

// The list window and the page around it: which list a file is, what is kept, and what a tab gets of a drawing.

const book = (file: string, text: string, sheet: string | null = null, sheets: string[] = []): Book => ({ file, text, sheet, sheets, notes: [], bytes: new Uint8Array() });
/** The list that comes of opening files one after the other, when each is used as it is. */
const opened = (...books: Book[]) => books.reduce<Draft[]>((known, b) => {
  const next = listFor(b, known, 1);
  return [...known.filter((d) => d.list.name !== next.list.name), next];
}, []);

test('a file that was opened before is the list as it was left, and another file of its name is another list', () => {
  const first = listFor(book('order.csv', 'a'), [], 25.4);
  expect(first).toMatchObject({ list: { name: 'order.csv', text: 'a', unit_mm: 25.4 }, state: 'opened' });
  expect(first.like).toBeUndefined();
  // Corrected in the window since, or used and opened with a saved project.
  const corrected: Draft = { ...first, list: { ...first.list, text: 'corrected' }, state: 'typed' };
  expect(listFor(book('order.csv', 'a'), [corrected], 1).list.text).toBe('corrected');
  expect(listFor(book('order.csv', 'corrected'), [{ ...corrected, book: null }], 1).list.name).toBe('order.csv');
  // Another text under the name: in the unit of the one before, which it may replace.
  expect(listFor(book('order.csv', 'b'), [corrected], 1)).toMatchObject({ list: { name: 'order (2).csv', text: 'b', unit_mm: 25.4 }, like: ['order.csv'] });
  expect(opened(book('order.csv', 'a'), book('order.csv', 'b'), book('order.csv', 'c'), book('order.csv', 'b')).map((d) => [d.list.name, d.list.text]))
    .toEqual([['order.csv', 'a'], ['order (3).csv', 'c'], ['order (2).csv', 'b']]);
  // So do browsers call the second download of a name.
  expect(listFor(book('order (1).csv', 'b'), [first], 1)).toMatchObject({ list: { name: 'order (1).csv' }, like: ['order.csv'] });
  expect(listFor(book('order 2.csv', 'b'), [first], 1).like).toBeUndefined();
});

test('each sheet of a workbook is a list, also when the sheets have numbers for names', () => {
  const sheet = (name: string, text: string) => book('Meyer.xlsx', text, name, ['1', '2', 'Doors']);
  expect(opened(sheet('1', 'a'), sheet('2', 'b'), sheet('Doors', 'c'), sheet('2', 'd'), sheet('2', 'b')).map((d) => [d.list.name, d.like]))
    .toEqual([['Meyer (1).xlsx', undefined], ['Meyer (Doors).xlsx', undefined], ['Meyer (2) (2).xlsx', ['Meyer (2).xlsx']], ['Meyer (2).xlsx', undefined]]);
});

test('cells are told from sentences whatever separates them', () => {
  for (const text of ['Side\t4', 'Side;4;600;300', 'Side;4;600;300\nTop;2;500;300', 'Side,4,600,300', 'Side,4,600,300\nTop,2,500,300', 'Side 4 600 300\nTop 2 500 300',
    'Name;Stk\nLinks;2\nRechts;3', 'a.svg,2', 'a.svg,2\nb.svg,3', 'Side | 4 | 600 | 300', 'Side, 4, 600, 300', 'Part,Qty\nleft.dxf,3', 'Side;4;23 1/2;12"\nTop;1;30;11 3/4'])
    expect(hasCells(text), text).toBe(true);
  for (const text of ['Side', 'Side 720', 'Bracket\nLid\nBase', 'Order 4711, deliver Friday 9 am', 'Two notes about 2026\nand no parts', 'Please call me on 020 7946 0958 about the kitchen, thanks',
    'Calle Mayor, 12\n28013 Madrid', '12 High Street, London, N1 9GU', 'Hauptstr. 5, 10115 Berlin', 'Meet at 10, or at 11, or at 12.', 'Total 1,220 mm', '12,5', '1,220', '24, 25 and 26 December',
    'https://example.com/order?id=720,560;4', '+44 20 7946 0958', '2026-12-24 21 30 00', 'We need 4 of the sides, 2 tops and 1 back; send the bill to me.'])
    expect(hasCells(text), text).toBe(false);
});

// ---- In the app ----

const drop = (page: Page) => page.locator('.drop input[type=file]');
const rows = (page: Page) => page.locator('table.parts tbody tr');
/** The one part of a.svg is "a", or "a-1" by its id. */
const quantity = (page: Page, part: string) => page.getByLabel(new RegExp(`^Quantity of ${part}(-1)?$`));
const box = (page: Page) => page.getByLabel('The parts, one on each line');
/** What the page says of each list. */
const lines = (page: Page) => page.locator('.lists p');
const button = (page: Page, name: string | RegExp) => page.getByRole('button', { name, exact: true });
const heading = (page: Page) => page.getByRole('dialog').getByRole('heading');
/** "4 Shelf" for each row of the parts table. */
const parts = (page: Page) => rows(page).getByLabel(/^Quantity of /).evaluateAll((all) => (all as HTMLInputElement[]).map((quantity) => (
  `${quantity.value} ${quantity.getAttribute('aria-label')!.replace(/^Quantity of |-1$/g, '')}`)));
/** A list with these rows as an Excel file has them. */
const list = (name: string, ...lines: string[]) => csv(name, ['name;length;width;qty', ...lines, ''].join('\n'));
/** A plate with a word on it, which is not cut. */
const lettered = (name: string, width: number) => ({ name, mimeType: 'image/svg+xml', buffer: Buffer.from(
  `<svg xmlns="http://www.w3.org/2000/svg" width="${width}mm" height="40mm" viewBox="0 0 ${width} 40"><rect x="1" y="1" width="${width - 2}" height="38" fill="none" stroke="#000"/><text x="16" y="25" font-size="9">No. 12</text></svg>`) });
const paste = (page: Page, text: string) => page.evaluate((text) => {
  const data = new DataTransfer();
  data.setData('text/plain', text);
  document.body.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }));
}, text);

test('an answer about a drawing, and a corrected one, reach every tab that has it and no other', async ({ page }) => {
  await page.goto('/');
  await drop(page).setInputFiles([svg('a.svg', 100, 50), lettered('b.svg', 70), svg('c.svg', 90, 40),
    csv('order.csv', 'name;qty;material\na;2;Birch\nb;3;MDF\nb;4;Oak\nc;5;MDF\n')]);
  await button(page, 'Use these parts').click();
  const tab = (name: string) => page.getByRole('group', { name: 'Boards' }).getByRole('button', { name: new RegExp(`^${name}`) });
  expect(await parts(page)).toEqual(['2 a']);
  const question = page.getByRole('group', { name: 'Engraving', exact: true });
  await question.getByRole('button', { name: 'Engrave it' }).click();
  await expect(question).toHaveCount(0);
  expect(await parts(page)).toEqual(['2 a']);
  await expect(page.locator('.ready')).toContainText('2 pieces of 1 part ready.');
  for (const [name, all] of [['MDF', ['3 b', '5 c']], ['Oak', ['4 b']]] as const) {
    await tab(name).click();
    await expect(page.locator('table.parts .engraving path')).toHaveCount(1);
    expect(await parts(page)).toEqual(all);
    await expect(question).toHaveCount(0);
  }

  // Dropped on a tab that does not have it, which says where it went.
  await tab('Birch').click();
  await drop(page).setInputFiles(svg('b.svg', 77, 33));
  await expect(page.getByRole('status').filter({ hasText: 'b.svg' })).toHaveText('b.svg was replaced on the tabs MDF, Oak. This tab does not have it.');
  expect(await parts(page)).toEqual(['2 a']);
  await tab('MDF').click();
  await expect(page.locator('.said')).toHaveCount(0);
  await expect(rows(page).first()).toContainText('77 × 33 mm');
  expect(await parts(page)).toEqual(['3 b', '5 c']);
  // One step.
  await button(page, 'Undo').click();
  await button(page, 'Undo').click();
  await tab('MDF').click();
  await expect(rows(page).first()).toContainText('68 × 38 mm');
});

test('the layers of the drawings that have parts can be chosen after others were opened', async ({ page }) => {
  await page.goto('/');
  const panels = page.locator('details > summary').filter({ hasText: 'Layers and colours' });
  await drop(page).setInputFiles(svg('a.svg', 60, 30));
  await expect(rows(page)).toHaveCount(1);
  await drop(page).setInputFiles(svg('b.svg', 70, 30));
  await expect(panels).toHaveText(['Layers and colours — a.svg', 'Layers and colours — b.svg']);
  await button(page, /^Remove a(-1)?$/).click();
  await drop(page).setInputFiles(svg('c.svg', 80, 30));
  await expect(rows(page)).toHaveCount(2);
  await expect(panels).toHaveText(['Layers and colours — b.svg', 'Layers and colours — c.svg']);
});

test('an answer that Undo took back can be given again', async ({ page }) => {
  await page.goto('/');
  await drop(page).setInputFiles([svg('b.svg', 80, 60), lettered('a.svg', 70), { name: 'gap.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(
    '<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60"><path d="M5 5H95V55H5V5.3" fill="none" stroke="#000"/></svg>') }]);
  const engraved = page.locator('table.parts .engraving path');
  for (const time of ['first', 'again']) {
    await expect(rows(page), time).toHaveCount(2);
    await page.getByRole('button', { name: /^Close gaps up to/ }).click();
    await expect(rows(page), time).toHaveCount(3);
    await page.getByRole('group', { name: 'Engraving', exact: true }).getByRole('button', { name: 'Engrave it' }).click();
    await expect(engraved, time).toHaveCount(1);
    await button(page, 'Undo').click();
    await expect(engraved, time).toHaveCount(0);
    await button(page, 'Undo').click();
  }
});

test('a drawing that does not open any more stays in sight until it does, and its parts come back', async ({ page }) => {
  await page.goto('/');
  await drop(page).setInputFiles([svg('a.svg', 100, 50), lettered('b.svg', 70)]);
  await quantity(page, 'a').fill('6');
  const alert = page.getByRole('alert');
  await drop(page).setInputFiles({ name: 'a.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(
    '<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60"><path d="M5 5H95V55H5V5.3" fill="none" stroke="#000"/></svg>') });
  await expect(alert).toContainText('a.svg was not opened.');
  expect(await parts(page)).toEqual(['1 b']);
  // Neither another drawing nor an answer about one takes the message away, nor a LightBurn project that fails.
  await drop(page).setInputFiles(svg('c.svg', 80, 60));
  await expect(rows(page)).toHaveCount(2);
  await expect(alert).toContainText('a.svg was not opened.');
  const failed = alert.filter({ hasText: 'a.svg was not opened.' });
  await drop(page).setInputFiles({ name: 'broken.lbrn2', mimeType: 'application/xml', buffer: Buffer.from('<LightBurnProject') });
  await expect(page.locator('.error').filter({ hasText: 'No parts from this import were kept.' })).toBeVisible();
  await page.getByRole('group', { name: 'Engraving', exact: true }).getByRole('button', { name: 'Engrave it' }).click();
  await expect(page.locator('table.parts .engraving path')).toHaveCount(1);
  await expect(failed).toBeVisible();
  await page.getByRole('button', { name: /^Close gaps up to/ }).click();
  await expect(alert).toHaveCount(0);
  expect((await parts(page)).sort()).toEqual(['1 b', '1 c', '6 a']);
});

test('a LightBurn project starts with one set and no lists, and Undo leads back', async ({ page }) => {
  await page.goto('/');
  await drop(page).setInputFiles([svg('a.svg', 100, 50), list('order.csv', 'Shelf;300;200;2')]);
  await button(page, 'Use these parts').click();
  await page.getByLabel('Sets').fill('4');
  await page.getByLabel('Sets').press('Enter');
  await expect(quantity(page, 'Shelf')).toHaveValue('8');
  await drop(page).setInputFiles(fileURLToPath(new URL('../../crates/core/tests/fixtures/roundtrip.lbrn2', import.meta.url)));
  await expect(page.getByLabel('Project name')).toHaveValue('roundtrip');
  await expect(page.locator('.lists p')).toHaveCount(0);
  await expect(page.getByLabel('Sets')).toHaveValue('1');
  await page.getByLabel('Sets').fill('8');
  await page.getByLabel('Sets').press('Enter');
  expect((await parts(page)).every((row) => row.startsWith('8 '))).toBe(true);
  await button(page, 'Undo').click();
  await button(page, 'Undo').click();
  await expect(quantity(page, 'Shelf')).toHaveValue('8');
  await expect(page.getByLabel('Sets')).toHaveValue('4');
  await expect(page.locator('.lists p')).toHaveText(/^order.csv: 1 part/);
});

test('another file with the name of a list asks whether it takes its place', async ({ page }) => {
  await page.goto('/');
  const [one, two] = [list('order.csv', 'Shelf;300;200;4'), list('order.csv', 'Back;280;180;1')];
  const question = page.getByRole('group', { name: 'Lists with the same name' });
  // Both dropped together.
  await drop(page).setInputFiles([one, two]);
  await expect(page.getByRole('dialog')).toContainText('1 part, 4 pieces.');
  await button(page, 'Use these parts').click();
  await expect(question).toContainText('A list called order.csv is in the project already, with other rows.');
  await expect(heading(page)).toHaveText('Parts list: order.csv');
  await expect(button(page, 'Use these parts')).toHaveCount(0);
  await expect(button(page, /^Update the parts$/)).toHaveCount(0);
  await question.getByRole('button', { name: 'Add it as another list' }).click();
  await expect(page.locator('.lists p')).toHaveText([/^order\.csv: 1 part/, /^order \(2\)\.csv: 1 part/]);
  await expect(rows(page)).toHaveCount(2);

  await button(page, 'Undo').click();
  await expect(page.locator('.lists p')).toHaveText([/^order\.csv: 1 part/, /^order \(2\)\.csv: not used yet/]);
  await button(page, 'Open order (2).csv').click();
  await question.getByRole('button', { name: 'Use it instead of the one before' }).click();
  await expect(page.locator('.lists p')).toHaveText([/^order\.csv: 1 part/]);
  expect(await parts(page)).toEqual(['1 Back']);
  // What was there before is there again after Undo, and so is the question.
  await button(page, 'Undo').click();
  expect(await parts(page)).toEqual(['4 Shelf']);
  await drop(page).setInputFiles(two);
  await expect(question).toBeVisible();
  await button(page, 'Cancel').click();
  // The very same file is the list that is there.
  await drop(page).setInputFiles(one);
  await expect(button(page, 'Update the parts')).toBeEnabled();
  await expect(question).toHaveCount(0);
  await button(page, 'Close').last().click();
  await expect(page.locator('.lists p')).toHaveText([/^order\.csv: 1 part/]);
});

test('a list that is closed at the moment it is used is not used, and the next one stays', async ({ page }) => {
  await page.goto('/');
  await drop(page).setInputFiles(list('order.csv', 'Back;280;180;1'));
  await button(page, 'Use these parts').click();
  await button(page, 'Type sizes or paste a list…').click();
  await box(page).fill('Shelf 300x200 x4');
  await dropOn(page, '.list-dialog', list('order.csv', 'Door;500;400;2'));
  await expect(box(page)).toHaveValue(/Door/);
  await button(page, 'Add it as another list').evaluate((add: HTMLButtonElement) => {
    add.click();
    add.closest('dialog')!.dispatchEvent(new Event('cancel', { cancelable: true }));
  });
  await expect(box(page)).toHaveValue('Shelf 300x200 x4');
  await button(page, 'Use these parts').click();
  await expect(lines(page)).toHaveText([/^order\.csv: 1 part/, /^Typed sizes: 1 part/]);
  expect(await parts(page)).toEqual(['1 Back', '4 Shelf']);
});

test('the next version of a file that is only looked at takes its place', async ({ page }) => {
  await page.goto('/');
  await drop(page).setInputFiles(list('order.csv', 'Shelf;300;200;4'));
  await expect(page.getByRole('dialog')).toContainText('1 part, 4 pieces.');
  await dropOn(page, '.list-dialog', list('order.csv', 'Shelf;300;200;6'));
  await expect(page.getByRole('dialog')).toContainText('1 part, 6 pieces.');
  await button(page, 'Use these parts').click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.locator('.lists p')).toHaveText([/^order\.csv: 1 part/]);
  expect(await parts(page)).toEqual(['6 Shelf']);
});

test('a list can be looked at while the app nests, and is there when it is done', async ({ page }) => {
  await page.goto('/');
  await drop(page).setInputFiles([svg('a.svg', 100, 50), svg('b.svg', 80, 60)]);
  await quantity(page, 'a').fill('40');
  await page.getByLabel('Time').fill('300');
  await button(page, 'Nest').click();
  await expect(button(page, 'Nesting…').or(page.getByRole('progressbar')).first()).toBeVisible();
  await drop(page).setInputFiles(csv('order.csv', 'file;qty\na.svg;2\nb.svg;3\nc.svg;4\n'));
  const dialog = page.getByRole('dialog', { name: 'Parts list: order.csv' });
  await expect(dialog).toContainText('2 parts, 5 pieces.');
  await expect(button(page, 'Use these parts')).toBeDisabled();
  await expect(dialog).toContainText('The nest is still running. The list can be used when it is done, and stays here until then.');
  // A drawing cannot be opened now, which is said where it was dropped.
  await dropOn(page, '.list-dialog', svg('c.svg', 40, 40));
  await expect(dialog.getByRole('alert').first()).toHaveText('Wait for this to finish, or stop it, before opening another drawing.');
  await dialog.getByRole('button', { name: 'Close' }).last().click();
  await expect(page.locator('.lists p')).toHaveText(/^order\.csv: not used yet/);
  await page.getByRole('button', { name: /^(Cancel|Stop)/ }).click();
  await button(page, 'Open order.csv').click();
  await button(page, 'Use these parts').click();
  await expect(quantity(page, 'a')).toHaveValue('2');
});

test('a sheet that was corrected is there again as it was left', async ({ page }) => {
  await page.goto('/');
  const file = { name: 'Meyer.xlsx', mimeType: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet', buffer: workbook({
    Carcass: [['Part', 'Length', 'Width', 'Qty'], ['Side', 300, 200, 4]], Drawers: [['Part', 'Length', 'Width', 'Qty'], ['Front', 250, 90, 3]] }) };
  const sheet = page.getByLabel('Sheet of the workbook');
  await drop(page).setInputFiles(file);
  await expect(box(page)).toHaveValue(/Side\t300\t200\t4/);
  await box(page).fill('Part\tLength\tWidth\tQty\nSide\t310\t200\t4\n');
  await sheet.selectOption('Drawers');
  await expect(box(page)).toHaveValue(/Front/);
  // The window is the same one, and the focus where it was.
  await sheet.focus();
  await sheet.selectOption('Carcass');
  await expect(box(page)).toHaveValue(/Side\t310/);
  await expect(sheet).toBeFocused();
  await button(page, 'Use these parts').click();
  await expect(rows(page)).toContainText('310 × 200 mm');
  // A sheet that was only looked at leaves nothing behind.
  await expect(page.locator('.lists p')).toHaveText([/^Meyer \(Carcass\)\.xlsx: 1 part/]);

  // Also when it is in use, and changed again since.
  await button(page, 'Change Meyer (Carcass).xlsx').click();
  await sheet.selectOption('Drawers');
  await expect(box(page)).toHaveValue(/Front/);
  await sheet.selectOption('Carcass');
  await expect(box(page)).toHaveValue(/Side\t310/);
  await expect(button(page, 'Update the parts')).toBeVisible();
  await box(page).fill('Part\tLength\tWidth\tQty\nSide\t320\t200\t4\n');
  await page.keyboard.press('Escape');
  // And when the file is opened again.
  await drop(page).setInputFiles(file);
  await expect(box(page)).toHaveValue(/Side\t320/);
  await button(page, 'Discard the changes').click();
  await button(page, 'Change Meyer (Carcass).xlsx').click();
  await expect(box(page)).toHaveValue(/Side\t310/);
});

test('a list that Undo took out of the project is there after a reload', async ({ page }) => {
  await page.goto('/');
  await button(page, 'Type sizes or paste a list…').click();
  await box(page).fill('Shelf 300x200 x4');
  await button(page, 'Use these parts').click();
  await expect(quantity(page, 'Shelf')).toHaveValue('4');
  await button(page, 'Undo').click();
  await expect(lines(page)).toHaveText(['Typed sizes: not used yet Open Discard']);
  // The page writes its project down a moment after a change.
  await page.waitForTimeout(1500);
  await page.reload();
  await expect(lines(page)).toHaveText(['Typed sizes: not used yet Open Discard']);
  await button(page, 'Open Typed sizes').click();
  await expect(box(page)).toHaveValue('Shelf 300x200 x4');
  await button(page, 'Use these parts').click();
  await expect(quantity(page, 'Shelf')).toHaveValue('4');
  await expect(lines(page)).toHaveText(['Typed sizes: 1 part Change']);
});

test('what was typed and not used comes back with Undo after New', async ({ page }) => {
  await page.goto('/');
  await drop(page).setInputFiles(svg('a.svg', 100, 50));
  await expect(rows(page)).toHaveCount(1);
  await button(page, 'Type sizes or paste a list…').click();
  await box(page).fill('Shelf 600 x 300 4');
  await page.keyboard.press('Escape');
  await expect(page.locator('.lists p')).toHaveText(/^Typed sizes: not used yet/);
  await button(page, 'New').click();
  await expect(page.locator('.lists p')).toHaveCount(0);
  await button(page, 'Type sizes or paste a list…').click();
  await expect(box(page)).toHaveValue('');
  await page.keyboard.press('Escape');
  await button(page, 'Undo').click();
  await expect(rows(page)).toHaveCount(1);
  await expect(page.locator('.lists p')).toHaveText(/^Typed sizes: not used yet/);
  await button(page, 'Type sizes or paste a list…').click();
  await expect(box(page)).toHaveValue('Shelf 600 x 300 4');
});

test('beside the parts to cut, only what is cut is shown', async ({ page }) => {
  await page.goto('/');
  await drop(page).setInputFiles([svg('a.svg', 100, 50), svg('b.svg', 80, 60), svg('c.svg', 70, 60)]);
  const ready = page.locator('.ready');
  await expect(ready).toContainText('3 parts ready. Check their sizes, then press Nest.');
  await quantity(page, 'a').fill('0');
  await expect(ready).toContainText('2 parts ready.');
  await expect(ready.locator('li')).toHaveText([/80 × 60 mm/, /70 × 60 mm/]);
  await expect(ready).toContainText('One part has the quantity 0 and is not cut.');
  await quantity(page, 'b').fill('0');
  await quantity(page, 'c').fill('2');
  await expect(ready).toContainText('2 pieces of 1 part ready. Check its size');
  await quantity(page, 'c').fill('0');
  await expect(page.getByText('Nothing to cut yet: every part has the quantity 0. Type how many you need in the Qty column under Parts.')).toBeVisible();
  await expect(page.getByText('press Nest')).toHaveCount(0);
});

test('what is typed in the Sets box takes the place of the number in it', async ({ page }) => {
  await page.goto('/');
  await drop(page).setInputFiles(svg('a.svg', 100, 50));
  const sets = page.getByLabel('Sets');
  await sets.click();
  await page.keyboard.type('12');
  await page.keyboard.press('Tab');
  await expect(sets).toHaveValue('12');
  await expect(quantity(page, 'a')).toHaveValue('12');
  await page.keyboard.press('Shift+Tab');
  await page.keyboard.type('3');
  await page.keyboard.press('Enter');
  await expect(quantity(page, 'a')).toHaveValue('3');
  await page.keyboard.press('Tab');
  await page.keyboard.press('Shift+Tab');
  await page.keyboard.type('1');
  // A click while something is typed is for the caret.
  await sets.click();
  await page.keyboard.type('5');
  await page.keyboard.press('Tab');
  await expect(quantity(page, 'a')).toHaveValue('15');
});

test('the question about numbers in file names waits for its answer', async ({ page }) => {
  await page.goto('/');
  const question = page.getByRole('group', { name: 'Quantities in file names' });
  await drop(page).setInputFiles([svg('bracket_x4.svg', 60, 40), svg('2x lid.svg', 90, 40)]);
  await expect(question).toContainText('The names of 2 files say how many to cut');
  await drop(page).setInputFiles(lettered('other.svg', 70));
  await expect(rows(page)).toHaveCount(3);
  await expect(question).toContainText('The names of 2 files say how many to cut');
  // So does that about its text, which the next answer leaves alone.
  await question.getByRole('button', { name: 'Cut that many' }).click();
  await expect(question).toHaveCount(0);
  expect(await parts(page)).toEqual(['4 bracket_x4', '2 2x lid', '1 other']);
  await drop(page).setInputFiles(svg('last.svg', 50, 40));
  await expect(rows(page)).toHaveCount(4);
  await page.getByRole('group', { name: 'Engraving' }).getByRole('button', { name: 'Engrave it' }).click();
  await expect(page.locator('table.parts .engraving path')).toHaveCount(1);
  await expect(question).toHaveCount(0);
  expect(await parts(page)).toEqual(['4 bracket_x4', '2 2x lid', '1 other', '1 last']);
});

test('a list that is not wanted leaves nothing behind, and what was typed can be discarded', async ({ page, browserName }) => {
  test.skip(browserName === 'firefox', 'Firefox gives listeners an empty copy of a paste event made by a script');
  await page.goto('/');
  for (const n of [4, 5]) {
    await paste(page, `Side\t300\t200\t${n}`);
    await expect(heading(page)).toHaveText('Parts list: Pasted rows');
    await button(page, 'Cancel').click();
    await expect(page.getByRole('dialog')).toHaveCount(0);
    await expect(page.locator('.lists p')).toHaveCount(0);
  }
  // Rows that were changed are kept.
  await paste(page, 'Side\t300\t200\t4');
  await box(page).fill('Side\t300\t200\t6');
  await button(page, 'Close').last().click();
  await expect(page.locator('.lists p')).toHaveText(/^Pasted rows: not used yet/);
  await button(page, 'Discard Pasted rows').click();
  await expect(page.locator('.lists p')).toHaveText('Pasted rows was discarded. Bring it back');
  await expect(button(page, 'Bring it back')).toBeFocused();
  await page.keyboard.press('Enter');
  await button(page, 'Open Pasted rows').click();
  await expect(box(page)).toHaveValue('Side\t300\t200\t6');
  await page.getByRole('dialog').getByRole('button', { name: 'Discard', exact: true }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.locator('.lists p')).toHaveText('Pasted rows was discarded. Bring it back');
  // The next change takes the way back away.
  await page.getByLabel('Project name').fill('Lund');
  await expect(page.locator('.lists p')).toHaveCount(0);
});

test('of two lists that were dropped together each waits for a press of its own', async ({ page }) => {
  await page.goto('/');
  const both = [list('Order 1.csv', 'Shelf;300;200;4'), list('Order 2.csv', 'Back;280;180;1')];
  const use = button(page, 'Use these parts');
  /** The second press of a double click, where the first one was. */
  const again = async () => { for (const press of ['down', 'up'] as const) await page.mouse[press]({ clickCount: 2 }); };
  await drop(page).setInputFiles(both);
  await use.click();
  await expect(heading(page)).toHaveText('Parts list: Order 2.csv');
  await expect(use).toBeEnabled();
  await again();
  await expect(page.locator('.lists p')).toHaveText([/^Order 1\.csv: 1 part/, /^Order 2\.csv: not used yet/]);
  // It does not reach the page behind either.
  await page.evaluate(() => { addEventListener('click', ({ target }) => { document.title += ` ${(target as Element).tagName}`; }); document.title = 'pressed:'; });
  await use.click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await again();
  await expect(page.locator('.lists p')).toHaveText([/^Order 1\.csv: 1 part/, /^Order 2\.csv: 1 part/]);
  // The next press counts again.
  await button(page, 'New').click();
  await expect(page).toHaveTitle('pressed: BUTTON BUTTON');

  // Escape goes on to the second, and leaves that one too.
  await drop(page).setInputFiles(both);
  await expect(heading(page)).toHaveText('Parts list: Order 1.csv');
  await expect(page.getByRole('dialog')).toContainText('Order 2.csv comes next.');
  await page.keyboard.press('Escape');
  await expect(heading(page)).toHaveText('Parts list: Order 2.csv');
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.locator('.lists p')).toHaveCount(0);
  await button(page, 'Type sizes or paste a list…').click();
  await expect(box(page)).toHaveValue('');
});

test('a list that was in the window comes back after the one that was opened there', async ({ page }) => {
  await page.goto('/');
  await button(page, 'Type sizes or paste a list…').click();
  await box(page).fill('Shelf 300x200 x4');
  await dropOn(page, '.list-dialog', { name: 'broken.xlsx', buffer: Buffer.from('PK\x03\x04 and nothing that a workbook has') });
  await expect(page.getByRole('dialog').getByRole('alert').first()).toContainText('broken.xlsx was not opened.');
  await expect(box(page)).toHaveValue('Shelf 300x200 x4');
  await dropOn(page, '.list-dialog', list('order.csv', 'Back;280;180;1'));
  await expect(heading(page)).toHaveText('Parts list: order.csv');
  await expect(page.getByRole('dialog')).toContainText('Typed sizes comes next.');
  await button(page, 'Use these parts').click();
  await expect(box(page)).toHaveValue('Shelf 300x200 x4');
  await button(page, 'Use these parts').click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  expect((await parts(page)).sort()).toEqual(['1 Back', '4 Shelf']);
});

test('on a phone the buttons of the window are in sight, and no heading breaks', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await drop(page).setInputFiles(csv('kitchen.csv', ['Part;Length;Width;Qty;Grain', ...Array.from({ length: 40 }, (_, i) => (
    `Drawer front/back inner ${i};${720 + i};50.5;${i + 1};length`)), 'Door;;;2;', ''].join('\n')));
  // Once it is read: before that there is little in the window.
  const heads = page.locator('.list-parts thead th');
  await expect(heads).toHaveCount(4);
  const use = button(page, 'Use these parts');
  await expect(use).toBeInViewport({ ratio: 1 });
  await expect(button(page, 'Cancel')).toBeInViewport({ ratio: 1 });
  expect((await use.boundingBox())!.height).toBeGreaterThanOrEqual(32);
  expect(await heads.evaluateAll((all) => all.map((th) => {
    const range = document.createRange();
    range.selectNodeContents(th);
    return [th.textContent, new Set([...range.getClientRects()].map((r) => Math.round(r.top))).size];
  }))).toEqual([['Part', 1], ['Size', 1], ['Grain along', expect.any(Number)], ['Pieces', 1]]);
  // One thing comes below the other, down to the end, and the page behind does not scroll sideways.
  const [problems, table, notes] = await Promise.all(['.list-problems', '.list-parts table', '.list-notes'].map(async (what) => (await page.locator(what).boundingBox())!));
  expect(table.y).toBeGreaterThanOrEqual(problems.y + problems.height);
  expect(notes.y).toBeGreaterThanOrEqual(table.y + table.height);
  await page.locator('.list-notes').scrollIntoViewIfNeeded();
  await expect(page.locator('.list-notes')).toBeInViewport();
  await expect(use).toBeInViewport({ ratio: 1 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});

test('nothing in the window moves while a list is typed', async ({ page }) => {
  await page.goto('/');
  const rows = Array.from({ length: 40 }, (_, i) => `Shelf ${i} ${300 + i}x200 x4`).join('\n');
  for (const size of [{ width: 1280, height: 720 }, { width: 390, height: 844 }]) {
    await page.setViewportSize(size);
    await button(page, 'Type sizes or paste a list…').click();
    const places = () => Promise.all([box(page), button(page, 'Use these parts')].map(async (what) => { const { x, y } = (await what.boundingBox())!; return [x, y]; }));
    const at = await places();
    for (const [text, read] of [['Shelf 300x200 x4', '1 part, 4 pieces.'], [`${rows}\nDoor\nLid`, '2 rows could not be used'], ['Door', '1 row could not be used']]) {
      await box(page).fill(text);
      await expect(page.locator('.list-read')).toContainText(read);
      expect(await places()).toEqual(at);
    }
    await page.keyboard.press('Escape');
    await button(page, 'Discard Typed sizes').click();
  }
});

test('cells that need a row of titles open the window, whatever separates them', async ({ page, browserName }) => {
  test.skip(browserName === 'firefox', 'Firefox gives listeners an empty copy of a paste event made by a script');
  await page.goto('/');
  for (const text of ['Side;4;600;300', 'Side,4,600,300\nTop,2,500,300', 'Side 4 600 300\nTop 2 500 300', 'a.svg,2']) {
    await paste(page, text);
    await expect(box(page)).toHaveValue(`${text}\n`);
    await expect(page.locator('.list-read .error, .list-problems').first()).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.getByRole('dialog')).toHaveCount(0);
  }
  for (const text of ['Order 4711, deliver Friday 9 am', 'Calle Mayor, 12\n28013 Madrid', 'Side']) await paste(page, text);
  // Were one of them a list, it would be in the window by now.
  await paste(page, 'Part\tLength\tWidth\tQty\nLast\t300\t200\t4');
  await expect(box(page)).toHaveValue(/Last/);
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toHaveCount(0);
});

test('what is typed right after the window was asked for is in it', async ({ page }) => {
  await page.goto('/');
  // Before the browser draws again.
  const focused = await button(page, 'Type sizes or paste a list…').evaluate((asked: HTMLButtonElement) => new Promise((resolve) => {
    asked.click();
    setTimeout(() => resolve(document.activeElement?.getAttribute('aria-label')));
  }));
  expect(focused).toBe('The parts, one on each line');
  await page.keyboard.type('Shelf 300x200 x4');
  await expect(box(page)).toHaveValue('Shelf 300x200 x4');
  await page.keyboard.press('Escape');
  await button(page, 'Open Typed sizes').focus();
  await page.keyboard.press('Enter');
  await page.keyboard.type('1');
  await expect(box(page)).toHaveValue('Shelf 300x200 x41');
});

test('the focus goes back to the button that opened the window', async ({ page }) => {
  await page.goto('/');
  const type = button(page, 'Type sizes or paste a list…');
  const use = button(page, 'Use these parts');
  await type.focus();
  await page.keyboard.press('Enter');
  await expect(box(page)).toBeFocused();
  await page.keyboard.type('Shelf 300x200 x4');
  await page.keyboard.press('Escape');
  await expect(type).toBeFocused();
  // That button is gone when its list is used, also with another list in between.
  await button(page, 'Open Typed sizes').focus();
  await page.keyboard.press('Enter');
  await expect(box(page)).toBeFocused();
  await dropOn(page, '.list-dialog', list('order.csv', 'Back;280;180;1'));
  for (const text of [/Back/, /Shelf/]) {
    await expect(box(page)).toHaveValue(text);
    await expect(use).toBeEnabled();
    await use.press('Enter');
  }
  await expect(quantity(page, 'Shelf')).toHaveValue('4');
  await expect(type).toBeFocused();
  await button(page, 'Change Typed sizes').focus();
  await page.keyboard.press('Enter');
  await expect(box(page)).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(button(page, 'Change Typed sizes')).toBeFocused();
});
