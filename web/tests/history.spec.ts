import { expect, test, type Page } from '@playwright/test';
import { fileURLToPath } from 'node:url';
import { begin, close, file, record, redo, settle, undo } from '../src/history.js';
import type { History } from '../src/history.js';
import { asksTheSame, emptyJob, openJob, projectOf, same, withEdit } from '../src/job.js';
import type { Job } from '../src/job.js';
import type { CheckReport, Layout, Library, NestResult, Placement, Project } from '../src/types.js';
import { openSaved } from './projects.js';
import { zipEntry } from './zip-entry.js';

// Undo and Redo for the whole job, layouts that come back when a number is put back, and what a search or an engine
// that comes to nothing leaves behind. The first half is about the history itself, the second about the app.
const example = (name: string) => fileURLToPath(new URL(`../../examples/${name}`, import.meta.url));

const placement = (part_id: string, copy_index: number, x: number, sheet_id = 'sheet-0'): Placement => (
  { part_id, copy_index, sheet_id, transform: { translation: [x, 0], rotation_radians: 0, mirrored: false } });
const layoutOf = (...placements: Placement[]): Layout => ({ version: 1, units: 'mm',
  sheets: [...new Set(placements.map((p) => p.sheet_id))].map((id) => ({ id, stock_id: 'sheet-type-1' })), placements });
const PASSED: CheckReport = { valid: true, violation_count: 0, violations: [], metrics: null };
const nested = (...placements: Placement[]): NestResult => (
  { layout: layoutOf(...placements), validation: PASSED, seed: 0, seconds: 1, repeatable: false, parts_in_holes: 0 });

const library = (size = 10): Library => ({ version: 1, tolerance: 0, warnings: [], parts: [{ id: 'a', source: 'a.svg#rect:1', area_mm2: size * size,
  holes: [], bounds_mm: [0, 0, size, size], polygon: { outer: [[0, 0], [size, 0], [size, size], [0, size]], holes: [] } }] });
/** A job for `quantity` squares, with its layout if one is given. */
const job = (quantity: number, result: NestResult | null = null, more: Partial<Job> = {}): Job => {
  const empty = emptyJob();
  return { ...empty, id: 'one', library: library(), result, ...more,
    request: { ...empty.request, parts: [{ id: 'a', quantity, rotations: { kind: 'list', degrees: [0] }, allow_mirror: false, priority: 1 }] } };
};
const ask = (j: Job, quantity: number): Job => ({ ...j, request: { ...j.request, parts: [{ ...j.request.parts[0], quantity }] } });
/** One change after another, each its own step. */
const steps = (first: Job, ...changes: ((j: Job) => Job)[]): History => changes.reduce((h, to) => record(h, to(h.present)), begin(first));
const quantity = (j: Pick<Job, 'request'>) => j.request.parts[0].quantity;

test('a change is a step, and one that leaves everything as it was is none', () => {
  const h = steps(job(4), (j) => ask(j, 5), (j) => ({ ...j, name: 'Lamp' }));
  expect(h.past.map(quantity)).toEqual([4, 5]);
  // The same number again, or a drawing opened again with the same content.
  expect(record(h, ask(h.present, 5))).toBe(h);
  expect(record(h, { ...h.present, library: library() })).toBe(h);
  const back = undo(undo(h)!)!;
  expect([quantity(back.present), back.present.name, back.past.length, back.future.length]).toEqual([4, h.past[0].name, 0, 2]);
  expect(undo(back)).toBeNull();
  expect(redo(redo(back)!)!.present).toBe(h.present);
  expect(redo(h)).toBeNull();
  // A new change after an undo takes the place of what was undone.
  expect(record(back, ask(back.present, 9)).future).toEqual([]);
});

test('the last hundred steps are kept', () => {
  const h = steps(job(1), ...Array.from({ length: 130 }, (_, i) => (j: Job) => ask(j, i + 2)));
  expect(h.past).toHaveLength(100);
  let back = h;
  while (undo(back)) back = undo(back)!;
  expect(quantity(back.present)).toBe(31);
});

test('changes by the same box or key are one step, until something else is changed', () => {
  const [visit, another] = [{}, {}];
  let h = record(begin(job(4)), ask(job(4), 1), visit);
  h = record(h, ask(h.present, 12), visit);
  expect(h.past.map(quantity)).toEqual([4]);
  h = record(h, ask(h.present, 13), another);
  h = record(h, { ...h.present, name: 'Lamp' });
  h = record(h, ask(h.present, 14), another);
  expect(h.past.map(quantity)).toEqual([4, 12, 13, 13]);
  // A search began, and typing goes on in the same box: what was searched for stays a step.
  expect(record(close(h), ask(h.present, 5), another).past.map(quantity)).toEqual([4, 12, 13, 13, 14]);
  // Typing that ends where it began is no step, and the next key begins one.
  let slip = record(begin(job(4)), ask(job(4), 41), visit);
  slip = record(slip, ask(slip.present, 4), visit);
  expect([slip.past.length, quantity(slip.present)]).toEqual([0, 4]);
  slip = record(slip, ask(slip.present, 5), visit);
  expect(slip.past.map(quantity)).toEqual([4]);
});

test('a request that is as it was brings back the layout made for it, with its locks and cut marks', () => {
  const four = nested(...[0, 1, 2, 3].map((i) => placement('a', i, 20 * i, i < 2 ? 'sheet-0' : 'sheet-1')));
  const marked = { ...job(4, four), locked: new Set(['a#0', 'a#1', 'a#3']), cut: new Set(['sheet-0']), edited: true };
  let h = steps(marked, (j) => ask(j, 5));
  // The locked parts wait for the next Nest; the layout is gone from the screen, not from the history.
  expect(h.present.result).toBeNull();
  expect(h.present.kept!.placements.map((p) => p.copy_index)).toEqual([0, 1, 3]);
  expect(h.present.cut).toEqual(new Set(['sheet-0']));
  h = steps(h.present, () => h.present);
  h = [5, 7, 4].reduce((s, n) => record(s, ask(s.present, n)), steps(marked, (j) => ({ ...j, name: 'Lamp' })));
  expect(h.present.result).toBe(four);
  expect([h.present.locked, h.present.cut, h.present.kept, h.present.edited]).toEqual([marked.locked, marked.cut, null, true]);
  expect(h.present.name).toBe('Lamp');
  // Not for other drawings, nor for another job that asks for the same.
  expect(record(h, { ...ask(h.present, 5), library: library(11) }).present.result).toBeNull();
  expect(steps(marked, (j) => ({ ...openJob(j), library: j.library }), () => ({ ...job(4), id: 'two' })).present.result).toBeNull();
  // What was undone counts as well.
  const undone = undo(steps(job(3), (j) => ask(j, 4), (j) => ({ ...j, result: four })))!;
  expect(record(undo(undone)!, ask(job(3), 4)).present.result).toBe(four);
});

test('ticking and clearing a box asks for the same as never touching it', () => {
  const plain = job(4);
  const lines = (common_line: NonNullable<Job['request']['common_line']>): Job => ({ ...plain, request: { ...plain.request, common_line } });
  expect(asksTheSame(lines({ kerf_mm: 1 }), lines({ kerf_mm: 1, search_bonus: false, tool_paths: undefined }))).toBe(true);
  expect(asksTheSame(lines({ kerf_mm: 1 }), lines({ kerf_mm: 1, search_bonus: true }))).toBe(false);
  expect(asksTheSame(plain, lines({ kerf_mm: 1 }))).toBe(false);
  const two = (...ids: string[]) => ({ ...plain, request: { ...plain.request, parts: ids.map((id) => ({ ...plain.request.parts[0], id })) } });
  expect(asksTheSame(two('a', 'b'), two('b', 'a'))).toBe(true);
  // For the choices of an import, an empty list is not the same as none: it says that no layer is cut.
  expect(same({ layers: [] }, {})).toBe(false);
  expect(same({ count: null, name: undefined }, {})).toBe(true);
});

test('a layout stays away if it would move a part that is locked by now, or add one to a sheet that is cut', () => {
  const early = nested(placement('a', 0, 0), placement('a', 1, 20));
  const late = nested(placement('a', 0, 50), placement('a', 1, 70), placement('a', 2, 90));
  const lockedNow = steps(job(2, early), (j) => ask(j, 3), (j) => ({ ...j, result: late, locked: new Set(['a#0']) }), (j) => ask(j, 2));
  expect(lockedNow.present.result).toBeNull();
  expect(lockedNow.present.kept!.placements).toEqual([late.layout.placements[0]]);
  // Part 0 is where it was, but the early layout has another part on the sheet that is cut by now.
  const one = nested(early.layout.placements[0]);
  const cutNow = steps(job(2, early), (j) => ask(j, 1), (j) => ({ ...j, result: one, locked: new Set(['a#0']), cut: new Set(['sheet-0']) }), (j) => ask(j, 2));
  expect([cutNow.present.result, cutNow.present.cut]).toEqual([null, new Set(['sheet-0'])]);
  // Locked in place, on a sheet that is not cut: the layout can be back, and the part stays locked.
  const same = steps(job(2, early), (j) => ask(j, 1), (j) => ({ ...j, result: one, locked: new Set(['a#0']) }), (j) => ask(j, 2));
  expect([same.present.result, same.present.locked]).toEqual([early, new Set(['a#0'])]);
});

test('a number on the way to the one that is typed changes nothing for the layout', () => {
  // One copy was nested and locked before; on the way from 3 to 12 the box says 1.
  const single = nested(placement('a', 0, 200));
  const three = nested(placement('a', 0, 0), placement('a', 1, 20), placement('a', 2, 40));
  const visit = {};
  let h = steps(job(1, single, { locked: new Set(['a#0']) }), (j) => ({ ...ask(j, 3), kept: null, locked: new Set() }),
    (j) => ({ ...j, result: three, kept: null, locked: new Set() }));
  h = record(h, ask(h.present, 1), visit);
  expect(h.present.result).toBe(single);
  h = record(h, ask(h.present, 12), visit);
  expect([h.present.result, h.present.kept, h.present.locked]).toEqual([null, null, new Set()]);
  expect(undo(h)!.present.result).toBe(three);
});

test('an edited layout counts as invalid until its own check has answered, wherever it is by then', () => {
  const first = nested(placement('a', 0, 0));
  const moved = layoutOf(placement('a', 0, 5));
  let h = steps(job(1, first), (j) => withEdit(j, moved), (j) => ask(j, 2));
  const edited = h.past[1].result!;
  expect([edited.validation.valid, edited.validation.pending]).toEqual([false, true]);
  // What a project saved at this moment says about its layout.
  expect(projectOf(h.past[1]).result!.validation.valid).toBe(false);
  h = settle(h, moved, PASSED);
  expect(h.past[0].result).toBe(first);
  expect([h.past[1].result!.validation, h.past[1].edited]).toEqual([PASSED, true]);
  expect(undo(h)!.present.result!.layout).toBe(moved);
});

test('a layout found after the job went on is filed where it was asked for', () => {
  const found = nested(placement('a', 0, 0));
  const asked = job(1);
  const h = steps(asked, (j) => ({ ...j, name: 'Lamp' }), (j) => ask(j, 2), (j) => ask(j, 3));
  const filed = file(h, asked, (j) => ({ ...j, result: found }));
  expect(filed.present).toBe(h.present);
  expect(filed.past.map((j) => [quantity(j), j.name, j.result])).toEqual(
    [[1, asked.name, null], [1, 'Lamp', null], [1, 'Lamp', found], [2, 'Lamp', null]]);
  expect(record(filed, ask(h.present, 1)).present.result).toBe(found);
  // Another job by now: there is no place for it.
  const other = begin(job(1, null, { id: 'two' }));
  expect(file(other, asked, (j) => ({ ...j, result: found }))).toBe(other);
});

test('a saved project has the job in it, and gives it back', () => {
  const four = nested(...[0, 1, 2, 3].map((i) => placement('a', i, 20 * i, i < 2 ? 'sheet-0' : 'sheet-1')));
  const full: Job = { ...job(4, four, { name: 'Lamp', lightburnOutline: false, locked: new Set(['a#0', 'a#1', 'a#3']), cut: new Set(['sheet-0']) }),
    board: { label: '18 mm', at: 1 }, seconds: 7, workers: 2, seed: 3, repeatable: true };
  const waiting = record(begin(full), ask(full, 5)).present;
  full.boards = [{ ...waiting, label: '6 mm', at: 0 }, { ...job(2), label: '3 mm', at: 2, fresh: true }];
  const stored: Project = JSON.parse(JSON.stringify(projectOf(full)));
  const now = { ...emptyJob(), seconds: 60 };
  const opened = openJob(now, stored);
  for (const key of ['name', 'lightburnOutline', 'library', 'request', 'result', 'locked', 'cut', 'kept', 'board'] as const) {
    expect(opened[key], key).toEqual(full[key]);
  }
  expect(opened.boards.map((b) => [b.label, b.at, !!b.fresh, b.kept, b.cut, quantity(b)])).toEqual(
    [['6 mm', 0, false, waiting.kept, new Set(['sheet-0']), 5], ['3 mm', 2, true, null, new Set(), 2]]);
  // How to search stays as it is set, and it is a job of its own.
  expect([opened.seconds, opened.id === full.id, opened.id === now.id]).toEqual([60, false, false]);
  // A project saved before any of the optional fields existed.
  const { version, name, library: drawn, request, result, savedAt } = stored;
  const old = openJob(now, { version, name, library: drawn, request, result, savedAt });
  expect([old.lightburnOutline, old.locked.size, old.cut.size, old.kept, old.board, old.boards]).toEqual([true, 0, 0, null, null, []]);
});

const undoButton = (page: Page) => page.getByRole('button', { name: 'Undo', exact: true });
const redoButton = (page: Page) => page.getByRole('button', { name: 'Redo', exact: true });
const rows = (page: Page) => page.locator('table.parts tbody tr');
const summary = (page: Page) => page.locator('.summary');
const downloads = (page: Page) => page.getByRole('button', { name: 'Download all sheets (ZIP)' });
type Drawing = { name: string; mimeType: string; buffer: Buffer };
const drop = (page: Page, files: string | Drawing | Drawing[]) => page.locator('.drop input[type=file]').setInputFiles(files);
const drawing = (name: string, text: string): Drawing => ({ name, mimeType: 'application/octet-stream', buffer: Buffer.from(text) });
const svg = (name: string, shapes: string) => drawing(name, `<svg width="200mm" height="200mm" viewBox="0 0 200 200">${shapes}</svg>`);

/** A search ends here with its first layout and not with its time, so a slow machine only takes longer. */
async function firstLayout(page: Page) {
  const found = page.getByRole('button', { name: 'Stop and use this layout' });
  await expect(found.or(summary(page)).or(page.getByRole('alert')).first()).toBeVisible({ timeout: 90_000 });
  // The search may have come to its end meanwhile, so there is no waiting for the button.
  await page.evaluate(() => [...document.querySelectorAll('button')].find((b) => b.textContent === 'Stop and use this layout')?.click());
}
async function nest(page: Page) {
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await firstLayout(page);
  await expect(summary(page)).toContainText('valid', { timeout: 30_000 });
}
/** examples/parts.svg is a frame, a washer, a bracket and a tab; one worker searches. */
async function start(page: Page) {
  await page.goto('/');
  await drop(page, example('parts.svg'));
  await expect(rows(page)).toHaveCount(4);
  await page.getByLabel('Time').fill('60');
  await page.getByText('Advanced').click();
  await page.getByLabel('Workers').fill('1');
}
/** One plate at the bottom of an empty sheet: it can go up, and it is so wide that 10 mm to the left is over the edge. */
async function onePlate(page: Page) {
  await page.goto('/');
  await drop(page, svg('plate.svg', '<rect width="580" height="20"/>'));
  await page.getByLabel('Time').fill('60');
  await nest(page);
  return page.getByRole('button', { name: '1 plate #1', exact: true });
}
/** The real engine, which gets no message of the type `hold` names until `release`. */
type Held = { hold: string | null; held: { engine: Worker; send: () => void }[] };
const holdBack = (page: Page) => page.addInitScript(() => {
  const app = Object.assign(window as unknown as Held, { hold: null, held: [] });
  const Engine = window.Worker;
  window.Worker = class extends Engine {
    postMessage(message: { type?: string }) {
      const send = () => super.postMessage(message);
      if (message.type && message.type === app.hold) app.held.push({ engine: this, send }); else send();
    }
  };
});
const hold = (page: Page, type: string) => page.evaluate((t) => { (window as unknown as Held).hold = t; }, type);
const release = (page: Page) => page.evaluate(() => {
  const app = window as unknown as Held;
  app.hold = null;
  app.held.splice(0).forEach(({ send }) => send());
});
/** The engine that was asked for what is held back stops instead of answering. */
const stopEngine = (page: Page) => expect.poll(() => page.evaluate(() => {
  const asked = (window as unknown as Held).held.shift();
  asked?.engine.dispatchEvent(new ErrorEvent('error', { message: 'out of memory' }));
  return !!asked;
})).toBe(true);
async function project(page: Page): Promise<Project> {
  const [archive] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Save as a file' }).click()]);
  return JSON.parse(zipEntry(await archive.path(), 'project.json'));
}
const away = (page: Page) => page.getByRole('heading', { name: 'Nestbolt', exact: true }).click();

test('putting a number back brings the layout back, with its locks and its cut mark', async ({ page }) => {
  await start(page);
  await nest(page);
  const before = await project(page);
  const quantity = page.getByLabel('Quantity of bracket');
  await quantity.fill('5');
  await away(page);
  await expect(summary(page)).toHaveCount(0);
  await expect(page.locator('.ready')).toContainText('8 pieces of 4 parts ready');
  await quantity.fill('1');
  await expect(summary(page)).toContainText('valid');
  await expect(downloads(page)).toBeEnabled();
  expect((await project(page)).result).toEqual(before.result);

  // Another number, and a layout with marks.
  await page.getByLabel('Sheet 1 is already cut').check();
  const spacing = page.getByLabel('Part spacing');
  await spacing.fill('1.5');
  await away(page);
  await expect(page.locator('.kept')).toContainText('4 locked pieces are kept in place.');
  await spacing.fill('1');
  await expect(page.getByLabel('Sheet 1 is already cut')).toBeChecked();
  await expect(page.locator('.edit-status')).toHaveText('4 of 4 pieces locked.');
  // The same drawing opened again asks for the same as well.
  await drop(page, example('parts.svg'));
  await expect(summary(page)).toContainText('4/4');
  expect((await project(page)).result!.layout).toEqual(before.result!.layout);
});

test('a part removed by mistake is back with its layout, by the button and by the keys', async ({ page }) => {
  await start(page);
  await page.getByLabel('Quantity of washer-outer').fill('3');
  await nest(page);
  const before = await project(page);
  const remove = page.getByRole('button', { name: 'Remove washer-outer', exact: true });
  await remove.click();
  await expect(rows(page)).toHaveCount(3);
  await expect(summary(page)).toHaveCount(0);
  await undoButton(page).click();
  await expect(rows(page)).toHaveCount(4);
  await expect(page.getByLabel('Quantity of washer-outer')).toHaveValue('3');
  await expect(downloads(page)).toBeEnabled();
  expect((await project(page)).result).toEqual(before.result);

  for (const again of ['Control+Shift+Z', 'Control+y']) {
    await page.keyboard.press(again);
    await expect(rows(page)).toHaveCount(3);
    await page.keyboard.press('Control+z');
    await expect(rows(page)).toHaveCount(4);
    await expect(summary(page)).toContainText('6/6');
  }
});

test('an import, a nest, New, Open and an example are one step each', async ({ page }) => {
  await page.goto('/');
  await expect(undoButton(page)).toBeDisabled();
  await expect(redoButton(page)).toBeDisabled();
  await start(page);
  // Back over Workers, Time and the import, and forward again.
  for (let i = 0; i < 3; i++) await undoButton(page).click();
  await expect(rows(page)).toHaveCount(0);
  await expect(undoButton(page)).toBeDisabled();
  // The button that was pressed last is disabled now; the keys work all the same.
  await page.keyboard.press('Control+y');
  for (let i = 0; i < 2; i++) await redoButton(page).click();
  await expect(rows(page)).toHaveCount(4);
  await expect(redoButton(page)).toBeDisabled();

  await nest(page);
  await undoButton(page).click();
  await expect(summary(page)).toHaveCount(0);
  await expect(rows(page)).toHaveCount(4);
  await redoButton(page).click();
  await expect(downloads(page)).toBeEnabled();

  const name = page.getByLabel('Project name');
  await name.fill('Lamp');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  const [zip] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Save as a file' }).click()]);
  const zipPath = await zip.path();
  await expect(page.locator('header').getByRole('status')).toHaveText('Saved');
  const isLamp = async () => {
    await expect(name).toHaveValue('Lamp');
    await expect(rows(page)).toHaveCount(4);
    await expect(summary(page)).toContainText('4/4');
    await expect(downloads(page)).toBeEnabled();
  };
  const isEmpty = async () => {
    await expect(name).toHaveValue('Untitled project');
    await expect(rows(page)).toHaveCount(0);
    await expect(summary(page)).toHaveCount(0);
  };
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await isEmpty();
  await undoButton(page).click();
  await isLamp();
  await redoButton(page).click();
  await isEmpty();
  for (const open of [() => openSaved(page, 'Lamp'), () => page.locator('input[type=file][accept*="zip"]').setInputFiles(zipPath)]) {
    await open();
    await isLamp();
    await undoButton(page).click();
    await isEmpty();
  }

  await page.getByRole('button', { name: 'Try an example: two finger-jointed boxes' }).click();
  await firstLayout(page);
  await expect(summary(page)).toContainText('12/12', { timeout: 30_000 });
  await undoButton(page).click();
  await isEmpty();
  await expect(page.getByRole('button', { name: /^Try an example/ }).first()).toBeVisible();
  await redoButton(page).click();
  await expect(summary(page)).toContainText('12/12');
  await expect(name).toHaveValue(/^Example: /);
  await expect(downloads(page)).toBeEnabled();
});

test('what is typed in a box is one step, and while it is there Ctrl+Z is the browser\'s own', async ({ page }) => {
  await start(page);
  await page.getByRole('button', { name: 'Remove frame', exact: true }).click();
  const quantity = page.getByLabel('Quantity of bracket');
  await quantity.selectText();
  await page.keyboard.type('125');
  await away(page);
  await page.keyboard.press('Control+z');
  await expect(quantity).toHaveValue('1');
  await expect(rows(page)).toHaveCount(3);
  await page.keyboard.press('Control+y');
  await expect(quantity).toHaveValue('125');

  // In the box, the browser takes back what was typed there. Then there is nothing of its own left, and it is the job's turn.
  await quantity.selectText();
  await page.keyboard.type('7');
  await page.keyboard.press('Control+z');
  await expect(quantity).toHaveValue('125');
  await expect(rows(page)).toHaveCount(3);
  await page.keyboard.press('Control+z');
  await expect(quantity).toHaveValue('1');
  await page.keyboard.press('Control+z');
  await expect(rows(page)).toHaveCount(4);
  // The name of the project is a box like any other.
  const name = page.getByLabel('Project name');
  await name.selectText();
  await page.keyboard.type('Lamp');
  await page.keyboard.press('Tab');
  await page.keyboard.press('Control+z');
  await expect(name).toHaveValue('Untitled project');
  await expect(rows(page)).toHaveCount(4);
});

test('in the window for parts lists Ctrl+Z takes back what is typed there, and nothing behind it', async ({ page }) => {
  await start(page);
  await page.getByLabel('Quantity of bracket').fill('5');
  await page.getByRole('button', { name: 'Type sizes or paste a list…' }).click();
  const list = page.getByRole('textbox', { name: 'The parts, one on each line' });
  await expect(list).toBeFocused();
  // Nothing is typed yet, and then more is taken back than there is.
  for (const text of ['', 'Shelf 300x200 x4']) {
    await page.keyboard.type(text);
    await expect(list).toHaveValue(text);
    for (let i = 0; i < 4; i++) await page.keyboard.press('Control+z');
    await expect(list).toHaveValue('');
    await expect(page.getByLabel('Quantity of bracket')).toHaveValue('5');
    await expect(rows(page)).toHaveCount(4);
  }
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await page.keyboard.press('Control+z');
  await expect(page.getByLabel('Quantity of bracket')).toHaveValue('1');
});

test('a mark "Already cut" that is taken back is said in words, because the pieces can move again', async ({ page }) => {
  const plate = await onePlate(page);
  const cut = page.getByLabel('Sheet 1 is already cut');
  await plate.focus();
  await page.keyboard.press('ArrowUp');
  await expect(page.locator('.edit-status')).toHaveText('Edited layout: valid.');
  await cut.check();
  await undoButton(page).click();
  await expect(cut).not.toBeChecked();
  const note = page.locator('.edit-bar').getByRole('status');
  await expect(note).toHaveText('Sheet 1 is no longer marked as already cut, so its pieces can move again.');
  // The next step back is the move that came before the mark.
  await undoButton(page).click();
  await expect(note).toHaveCount(0);
  await expect(page.locator('.edit-status')).toHaveText('');
  for (let i = 0; i < 2; i++) await redoButton(page).click();
  await expect(cut).toBeChecked();
  // Taken back by hand, its parts stay locked; the step forward to that says no more than is true.
  await cut.uncheck();
  await undoButton(page).click();
  await expect(cut).toBeChecked();
  await redoButton(page).click();
  await expect(note).toHaveText('Sheet 1 is no longer marked as already cut.');
});

test('a layout is offered for cutting only with its own check, and an undone one has it already', async ({ page }) => {
  await holdBack(page);
  const plate = await onePlate(page);
  const status = page.locator('.edit-status');
  // A held key is one move.
  await plate.focus();
  for (let i = 0; i < 4; i++) await page.keyboard.down('ArrowUp');
  await page.keyboard.up('ArrowUp');
  await expect(status).toHaveText('Edited layout: valid.');
  const moved = await project(page);

  await hold(page, 'validate');
  await plate.focus();
  await page.keyboard.press('ArrowUp');
  await expect(status).toHaveText('Checking the edited layout…');
  await expect(downloads(page)).toBeDisabled();
  await expect(page.getByRole('button', { name: 'Sheet 1 DXF', exact: true })).toBeDisabled();
  // The layout before it was checked long ago: it does not wait, although no check gets an answer now.
  await undoButton(page).click();
  await expect(status).toHaveText('Edited layout: valid.');
  await expect(downloads(page)).toBeEnabled();
  expect((await project(page)).result!.layout).toEqual(moved.result!.layout);
  await redoButton(page).click();
  await expect(downloads(page)).toBeDisabled();
  await release(page);
  await expect(downloads(page)).toBeEnabled();

  // Out of the sheet: closed, open again one step back, and closed again one step forward, without another check.
  await plate.focus();
  await page.keyboard.press('Shift+ArrowLeft');
  await expect(status).toContainText('Move the marked pieces or press Undo');
  await hold(page, 'validate');
  await undoButton(page).click();
  await expect(downloads(page)).toBeEnabled();
  await redoButton(page).click();
  await expect(status).toContainText('Move the marked pieces or press Undo');
  await expect(downloads(page)).toBeDisabled();
  await expect(summary(page)).toContainText('invalid');
  // One step takes back the whole of the held key.
  for (let i = 0; i < 3; i++) await undoButton(page).click();
  await expect(status).toHaveText('');
  await expect(downloads(page)).toBeEnabled();
});

test('a layout whose check gets no answer is not offered, and says so', async ({ page }) => {
  await holdBack(page);
  const plate = await onePlate(page);
  await hold(page, 'validate');
  await plate.focus();
  await page.keyboard.press('ArrowUp');
  // The engine stops, and so does the new one that is asked in its place.
  await stopEngine(page);
  await stopEngine(page);
  await expect(page.locator('.edit-status')).toContainText('This layout could not be checked, so it cannot be downloaded.');
  await expect(summary(page)).toContainText('not checked');
  await expect(downloads(page)).toBeDisabled();
  await expect(page.getByRole('alert')).toContainText('The nesting engine stopped (out of memory). Try again.');
  // The next action has an engine that works.
  await release(page);
  await page.keyboard.press('ArrowUp');
  await expect(page.locator('.edit-status')).toHaveText('Edited layout: valid.');
  await expect(downloads(page)).toBeEnabled();
});

test('cancelling a search brings back the layout there was before it', async ({ page }) => {
  await holdBack(page);
  await start(page);
  await nest(page);
  const before = await project(page);
  await hold(page, 'nest');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(summary(page)).toHaveCount(0);
  await expect(undoButton(page)).toBeDisabled();
  await page.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(page.getByRole('alert')).toHaveText('Cancelled. Your layout is as it was before.');
  await expect(downloads(page)).toBeEnabled();
  expect((await project(page)).result).toEqual(before.result);
  // The one before the last nest is a step away, too.
  await release(page);
  await nest(page);
  await undoButton(page).click();
  expect((await project(page)).result).toEqual(before.result);
});

test('a list changed during the search never shows the layout of the old one, and Undo leads to it', async ({ page }) => {
  await holdBack(page);
  await start(page);
  await hold(page, 'nest');
  await page.getByLabel('Project name').fill('Lamp');
  // Some browsers leave the focus where it is when a button is pressed, so typing can go on in the same box.
  const quantity = page.getByLabel('Quantity of bracket');
  await quantity.fill('2');
  await page.getByRole('button', { name: 'Nest', exact: true }).dispatchEvent('click');
  await expect(page.locator('.run progress')).toBeVisible();
  await expect(quantity).toBeFocused();
  await quantity.fill('4');
  await release(page);
  await firstLayout(page);
  await expect(page.getByRole('alert')).toContainText('Undo leads back to the layout it found; Nest searches for the job as it is now.', { timeout: 30_000 });
  await expect(summary(page)).toHaveCount(0);
  await expect(page.locator('.ready')).toContainText('7 pieces of 4 parts ready');
  await undoButton(page).click();
  await expect(quantity).toHaveValue('2');
  await expect(summary(page)).toContainText('5/5');
  await expect(downloads(page)).toBeEnabled();
  await expect(page.getByRole('alert')).toHaveCount(0);
  await undoButton(page).click();
  await expect(summary(page)).toHaveCount(0);
  await expect(quantity).toHaveValue('2');
  await undoButton(page).click();
  await expect(quantity).toHaveValue('1');

  // With only the name changed, the layout is the one that was asked for.
  await hold(page, 'nest');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await page.getByLabel('Project name').fill('Lantern');
  await release(page);
  await firstLayout(page);
  await expect(summary(page)).toContainText('4/4', { timeout: 30_000 });
  await expect(page.getByLabel('Project name')).toHaveValue('Lantern');
});

test('New ends a search, and nothing of it turns up in the next job', async ({ page }) => {
  await holdBack(page);
  await start(page);
  await hold(page, 'nest');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.locator('.run progress')).toBeVisible();
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await expect(rows(page)).toHaveCount(0);
  await expect(page.locator('.run progress')).toHaveCount(0);
  await expect(page.getByRole('alert')).toHaveCount(0);
  await undoButton(page).click();
  await expect(rows(page)).toHaveCount(4);
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeEnabled();

  // The same for drawings that are still being read.
  await hold(page, 'import');
  await drop(page, svg('late.svg', '<rect width="30" height="30"/>'));
  await expect(page.locator('.pending')).toBeVisible();
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await release(page);
  await expect(page.locator('.pending')).toHaveCount(0);
  await expect(rows(page)).toHaveCount(0);
});

test('Undo and Redo are in view on a laptop, however far the page is scrolled', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 620 });
  await start(page);
  await page.getByLabel('Quantity of frame').fill('60');
  await nest(page);
  await page.getByRole('button', { name: 'Remove washer-outer', exact: true }).click();
  await page.keyboard.press('Control+z');
  for (const panel of ['aside', '.results', '.results > .sheets']) {
    await page.locator(panel).evaluate((element) => { element.scrollTop = element.scrollHeight; });
  }
  await expect(page.locator('aside')).not.toHaveJSProperty('scrollTop', 0);
  await expect(undoButton(page)).toBeInViewport({ ratio: 1 });
  await expect(redoButton(page)).toBeInViewport({ ratio: 1 });
  await expect(redoButton(page)).toBeEnabled();
});

test('on a phone Undo stays in view beside the layout, and covers no message', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await expect(undoButton(page)).toBeHidden();
  await start(page);
  await nest(page);
  await page.getByRole('button', { name: 'Sheet 1 DXF', exact: true }).scrollIntoViewIfNeeded();
  expect(await page.evaluate(() => scrollY)).toBeGreaterThan(0);
  await expect(undoButton(page)).toBeInViewport({ ratio: 1 });
  await expect(redoButton(page)).toBeHidden();
  await undoButton(page).click();
  await expect(summary(page)).toHaveCount(0);
  await expect(redoButton(page)).toBeInViewport({ ratio: 1 });
  await page.evaluate(() => scrollTo(0, 0));
  await drop(page, svg('plate.svg', '<broken'));
  const message = page.getByRole('alert');
  await expect(message).toBeInViewport({ ratio: 1 });
  const [text, button] = [(await message.boundingBox())!, (await undoButton(page).boundingBox())!];
  expect(text.y + text.height).toBeLessThanOrEqual(button.y);
});

test('a failed import is one step: undone, the parts it took away are back and its message is gone', async ({ page }) => {
  await page.goto('/');
  await drop(page, svg('plate.svg', '<rect width="30" height="30"/><rect x="50" width="20" height="20"/>'));
  await expect(rows(page)).toHaveCount(2);
  await page.getByLabel('Quantity of plate-1').fill('6');
  await drop(page, svg('plate.svg', '<broken'));
  const alert = page.getByRole('alert');
  await expect(alert).toContainText('plate.svg was not opened.');
  await expect(rows(page)).toHaveCount(0);
  await undoButton(page).click();
  await expect(alert).toHaveCount(0);
  await expect(rows(page)).toHaveCount(2);
  await expect(page.getByLabel('Quantity of plate-1')).toHaveValue('6');
  await redoButton(page).click();
  await expect(alert).toContainText('plate.svg was not opened.');
  await page.getByRole('button', { name: 'New', exact: true }).click();

  // Leaving a file out can be taken back, and so can the choices for a drawing.
  await drop(page, [svg('plate.svg', '<rect width="30" height="30"/>'), svg('gap.svg', '<path d="M40 0 H60 V20 H40 V0.2"/>')]);
  await expect(alert).toContainText('gap.svg was not opened.');
  await page.getByRole('button', { name: 'Leave it out' }).click();
  await expect(alert).toHaveCount(0);
  await undoButton(page).click();
  await page.getByRole('button', { name: 'Close gaps up to 0.2 mm and import again' }).click();
  await expect(rows(page)).toHaveCount(2);
  await expect(page.getByLabel('Close larger gaps')).toBeChecked();
  await undoButton(page).click();
  await expect(rows(page)).toHaveCount(1);
  await expect(page.getByLabel('Close larger gaps')).not.toBeChecked();
  await expect(alert).toContainText('gap.svg was not opened.');
});

test('the same drawing can be picked again, and brings back a part that was removed', async ({ page }) => {
  await start(page);
  await page.getByRole('button', { name: 'Remove washer-outer', exact: true }).click();
  await expect(rows(page)).toHaveCount(3);
  const [picker] = await Promise.all([page.waitForEvent('filechooser'), page.locator('.drop input[type=file]').click()]);
  await picker.setFiles(example('parts.svg'));
  await expect(rows(page)).toHaveCount(4);
});

test('the same drawing can be dropped again, on the box that names it already as well', async ({ page, browserName }) => {
  test.skip(browserName !== 'chromium', 'only Chromium lets a test drop a file as a person does');
  await page.goto('/');
  const browser = await page.context().newCDPSession(page);
  const box = page.locator('.drop input[type=file]');
  for (const target of [box, box, page.locator('.drop span'), box]) {
    const { x, y, width, height } = (await target.boundingBox())!;
    for (const type of ['dragEnter', 'dragOver', 'drop'] as const) {
      await browser.send('Input.dispatchDragEvent', { type, x: x + width / 2, y: y + height / 2,
        data: { items: [], files: [example('parts.svg')], dragOperationsMask: 1 } });
    }
    await expect(rows(page)).toHaveCount(4);
    await page.getByRole('button', { name: 'Remove washer-outer', exact: true }).click();
    await expect(rows(page)).toHaveCount(3);
  }
});

test('boards are steps too, and each board has its layouts back', async ({ page }) => {
  await page.goto('/');
  // Two squares on one layer, and one on another.
  const square = (layer: string, x: number, size: number) => ['0', 'LWPOLYLINE', '8', layer, '90', '4', '70', '1',
    ...[[x, 0], [x + size, 0], [x + size, size], [x, size]].flatMap(([a, b]) => ['10', a, '20', b])];
  await drop(page, drawing('box.dxf', ['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC', '0', 'SECTION', '2', 'ENTITIES',
    ...square('18MM', 0, 100), ...square('18MM', 200, 60), ...square('6MM', 400, 80), '0', 'ENDSEC', '0', 'EOF', ''].join('\n')));
  await expect(rows(page)).toHaveCount(3);
  await page.getByLabel('Time').fill('60');
  const boards = page.getByRole('group', { name: 'Boards' });
  await boards.getByRole('button', { name: 'Nest each layer on its own sheets' }).click();
  await expect(rows(page)).toHaveCount(2);
  await nest(page);
  await boards.getByRole('button', { name: /^6MM/ }).click();
  await expect(rows(page)).toHaveCount(1);
  await page.keyboard.press('Control+z');
  await expect(rows(page)).toHaveCount(2);
  await expect(summary(page)).toContainText('2/2');
  await boards.getByRole('button', { name: 'Put all parts together again' }).click();
  await expect(rows(page)).toHaveCount(3);
  await undoButton(page).click();
  await expect(boards.getByRole('button', { name: /^18MM/ })).toContainText('1 sheet');
  for (let i = 0; i < 2; i++) await undoButton(page).click();
  await expect(rows(page)).toHaveCount(3);
  await expect(boards).toContainText('Are they different boards');
});

test('locked parts that wait for the next nest are in the saved project', async ({ page }) => {
  await start(page);
  await nest(page);
  await page.getByLabel('Sheet 1 is already cut').check();
  await page.getByLabel('Quantity of tab').fill('3');
  await expect(page.locator('.kept .sheet-head p')).toHaveText('600 × 400 mm · 4 pieces · already cut');
  const stored = await project(page);
  expect([stored.result, stored.kept!.placements.length, stored.cutSheets]).toEqual([null, 4, ['sheet-0']]);
  await page.getByLabel('Project name').fill('Lamp');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await openSaved(page, 'Lamp');
  await expect(page.locator('.kept .sheet-head p')).toHaveText('600 × 400 mm · 4 pieces · already cut');
  await nest(page);
  const after = await project(page);
  expect(after.result!.layout.placements).toHaveLength(6);
  expect(after.cutSheets).toEqual(['sheet-0']);
  for (const p of stored.kept!.placements) expect(after.result!.layout.placements).toContainEqual(p);
});

test('an engine that does not load, or stops, is replaced by the next action', async ({ page }) => {
  await holdBack(page);
  // The first time the engine's script is missing, the second time the engine itself, as after an update of the website.
  for (const files of ['**/assets/worker-*.js', '**/*.wasm']) {
    let refused = 0;
    await page.route(files, (route) => (refused++ ? route.fallback() : route.abort()));
  }
  // The first drawing is still being read when the engine for it is gone already.
  await page.addInitScript(() => {
    const [Engine, read] = [window.Worker, Blob.prototype.arrayBuffer];
    const gone = new Promise((resolve) => {
      window.Worker = class extends Engine {
        constructor(...script: ConstructorParameters<typeof Worker>) { super(...script); this.addEventListener('error', resolve); }
      };
    });
    Blob.prototype.arrayBuffer = async function () { await gone; return read.call(this); };
  });
  await page.goto('/');
  const alert = page.getByRole('alert');
  for (const why of ['', ' (Failed to fetch)']) {
    await drop(page, example('parts.svg'));
    await expect(alert).toContainText(`parts.svg was not opened. The nesting engine did not load${why}. Check your connection and try again, `
      + 'or save the project and reload the page.');
    await page.getByRole('button', { name: 'New', exact: true }).click();
  }
  const pick = async () => {
    const [picker] = await Promise.all([page.waitForEvent('filechooser'), page.locator('.drop input[type=file]').click()]);
    await picker.setFiles(example('parts.svg'));
  };
  await pick();
  await expect(rows(page)).toHaveCount(4);
  await expect(alert).toHaveCount(0);

  // It stops in the middle of reading a drawing.
  await hold(page, 'decode');
  await drop(page, svg('plate.svg', '<rect width="30" height="30"/>'));
  await stopEngine(page);
  await expect(alert).toContainText('plate.svg was not opened. The nesting engine stopped (out of memory). Try again.');
  await release(page);
  await drop(page, svg('other.svg', '<rect width="30" height="30"/>'));
  await expect(rows(page)).toHaveCount(5);
  await expect(alert).toHaveCount(0);
});
