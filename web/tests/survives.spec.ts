import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { emptyJob, MOST_TEXT, openJob, projectOf } from '../src/job.js';
import type { Job } from '../src/job.js';
import { describe, isNothing, isWork, lossOf, marksOf, nextName, stateOf, surplus, when } from '../src/project-state.js';
import type { Marks, Recent } from '../src/project-state.js';
import type { LibraryPart, NestResult, Project, Report } from '../src/types.js';
import { zip } from '../src/zip.js';
import { openFile, openSaved, projectIn, projectRow, saveAsFile } from './projects.js';

// A project is never lost without a word: not with the tab, not to another project, and not to one with the same name.
const example = readFileSync(new URL('../../examples/parts.svg', import.meta.url));
const svg = (name: string, w: number, h: number, more = '') => ({ name, mimeType: 'image/svg+xml', buffer: Buffer.from(
  `<svg xmlns="http://www.w3.org/2000/svg" width="${w}mm" height="${h}mm" viewBox="0 0 ${w} ${h}"><rect id="plate" width="${w}" height="${h}" fill="none" stroke="#000"/>${more}</svg>`) });
const drop = (page: Page) => page.locator('.drop input[type=file]');
const rows = (page: Page) => page.locator('table.parts tbody tr');
const news = (page: Page) => page.locator('.news').getByRole('status');
const state = (page: Page) => page.locator('header').getByRole('status');
const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true });
const quantity = (page: Page, id: string) => page.getByRole('spinbutton', { name: `Quantity of ${id}` });

/** A project with one part, under this name. */
async function make(page: Page, name: string, drawing = svg('a.svg', 40, 30)) {
  await drop(page).setInputFiles(drawing);
  await expect(rows(page)).toHaveCount(1);
  await page.getByLabel('Project name').fill(name);
}

// ---- How it stands to what was saved, and which are kept ----

const job = (more: Partial<Job> = {}): Job => {
  const empty = emptyJob();
  return { ...empty, id: 'one', ...more, request: { ...empty.request, parts: [{ id: 'a', quantity: 1, rotations: { kind: 'free' }, allow_mirror: false, priority: 1 }] } };
};
const SAVED = { name: 'Lamp', savedAt: '2026-12-24T18:00:00.000Z' };

test('the state says whether the project is as it was saved, and follows Undo', () => {
  const one = job();
  const two = { ...one, name: 'Lamp' };
  expect(stateOf(one)).toBe('unsaved');
  expect(stateOf(one, { begun: one })).toBe('untouched');
  expect(stateOf(two, { begun: one })).toBe('unsaved');
  const marks: Marks = { begun: one, saved: { ...SAVED, job: two } };
  expect([two, { ...two, sets: 2 }, one].map((j) => stateOf(j, marks))).toEqual(['saved', 'changed', 'untouched']);
  // The same content is the same, and how to search is no part of it.
  expect(stateOf({ ...two, request: structuredClone(two.request), seconds: 99, seed: 7, id: 'other' }, marks)).toBe('saved');
  // Deleted, or replaced under its name: what is on the page is not saved any more.
  expect(stateOf(two, { saved: { ...SAVED, job: two, gone: true } })).toBe('unsaved');
  expect([two, one].map((j) => stateOf(j, { file: two }))).toEqual(['file', 'changed']);
});

test('the validator\'s answer and the board on screen are no changes', () => {
  const result = { layout: { version: 1, units: 'mm', sheets: [], placements: [] }, seed: 0, seconds: 1, repeatable: false, parts_in_holes: 0,
    validation: { valid: false, pending: true, violation_count: 0, violations: [], metrics: null } } as NestResult;
  const before = job({ result });
  const checked = { ...before, result: { ...result, validation: { valid: true, violation_count: 0, violations: [], metrics: null } as Report } };
  expect(stateOf(checked, { saved: { ...SAVED, job: before } })).toBe('saved');
  const { request, library, locked, cut, kept, edited, choices, inventory, sheetMessages, origins } = before;
  const other = { request, library, result: null, locked, cut, kept, edited, choices, inventory, sheetMessages, origins };
  const left: Job = { ...before, board: { label: '6 mm', at: 0 }, boards: [{ ...other, label: '18 mm', at: 1 }] };
  const right: Job = { ...left, ...other, board: { label: '18 mm', at: 1 }, boards: [{ ...other, result, label: '6 mm', at: 0 }] };
  expect(stateOf(right, { saved: { ...SAVED, job: left } })).toBe('saved');
  expect(stateOf({ ...right, sets: 2 }, { saved: { ...SAVED, job: left } })).toBe('changed');
});

test('what is written down of a project tells later how it stood', () => {
  const now = job({ name: 'Lamp' });
  const before = job({ name: 'Lam' });
  for (const marks of [{}, { begun: now }, { saved: { ...SAVED, job: now } }, { saved: { ...SAVED, job: before } }, { file: now }, { file: before },
    { saved: { ...SAVED, job: before }, file: now }] as Marks[]) {
    const kept = describe(now, 'one', [], marks, false);
    expect(stateOf({ ...now, id: 'again' }, marksOf(kept, now)), JSON.stringify(Object.keys(marks))).toBe(stateOf(now, marks));
    expect(kept).toMatchObject({ name: 'Lamp', parts: 1, typed: 0 });
  }
  expect((['unsaved', 'changed', 'file', 'saved'] as const).map((state) => lossOf({ state, typed: 0 })))
    .toEqual(['was not saved', 'has changes that were not saved', '', '']);
  expect(lossOf({ state: 'saved', typed: 1 })).toBe('has a parts list that is not used yet');
  const empty = emptyJob();
  expect(isNothing(describe(empty, 'e', [], { begun: empty }, false))).toBe(true);
  expect(isNothing(describe({ ...empty, name: 'Lamp' }, 'e', [], { begun: empty }, false))).toBe(false);
  expect(isWork(describe(now, 'e', [], { begun: now }, false))).toBe(false);
  expect(isWork(describe(empty, 'e', [{ name: 'typed.txt', text: 'Shelf 30x20', unit_mm: 1 }], { begun: empty }, false))).toBe(true);
});

test('the ten newest are kept beside those that are open, and saved ones go first', () => {
  const recent = (id: string, at: number, state: Recent['state'] = 'unsaved'): Recent => ({ id, version: 1, name: id, from: [], parts: 1, typed: 0, at, state });
  const all = Array.from({ length: 12 }, (_, i) => recent(`p${i}`, i));
  expect(surplus(all, new Set())).toEqual(['p1', 'p0']);
  expect(surplus(all, new Set(['p0', 'p5']))).toEqual([]);
  expect(surplus([...all.slice(0, 10), recent('saved', 99, 'saved')], new Set())).toEqual(['saved']);
});

test('a second project of a name gets the next number, and a number that is the name stays', () => {
  expect(nextName('Lamp', ['Lamp'])).toBe('Lamp 2');
  expect(nextName('Lamp', ['Lamp', 'Lamp 2', 'Lamp 3'])).toBe('Lamp 4');
  expect(nextName('Lamp 2', ['Lamp', 'Lamp 2'])).toBe('Lamp 3');
  expect(nextName('Order 4711', ['Order 4711'])).toBe('Order 4711 2');
  expect(nextName('4711', ['4711'])).toBe('4711 2');
});

test('dates read as a person says them', () => {
  const now = new Date(2026, 11, 24, 9, 30);
  expect(when(new Date(2026, 11, 24, 0, 1).getTime(), now)).toMatch(/^today at .*01/);
  expect(when(new Date(2026, 11, 23, 23, 59).getTime(), now)).toMatch(/^yesterday at .*59/);
  expect(when(new Date(2026, 11, 22, 23, 59).getTime(), now)).toBe('22 December');
  expect(when(new Date(2025, 11, 24, 9, 0).getTime(), now)).toBe('24 December 2025');
});

test('a project keeps its drawings with what was chosen for them, unless they are very large', () => {
  const inventory = [{ file: 'a.svg', report: { silent_join_mm: 0, close_gaps_mm: null, closed_gaps: [], open_contours: [] } }];
  const drawn = job({ files: [{ name: 'a.svg', text: '<svg/>' }], choices: { 'a.svg': { layers: ['cut'] } }, inventory, closeGaps: true, gapLimit: 0.6,
    failures: [{ file: 'b.svg', message: 'broken' }], edited: true });
  const back = openJob(emptyJob(), JSON.parse(JSON.stringify(projectOf(drawn))));
  expect({ ...back, id: 'one' }).toEqual(drawn);
  const large = projectOf({ ...drawn, files: [{ name: 'a.svg', text: ' '.repeat(MOST_TEXT + 1) }] });
  expect([large.files, large.inventory, large.choices]).toEqual([undefined, undefined, drawn.choices]);
  // One that was saved before projects had them.
  const { files, inventory: _, choices, failures, closeGaps, gapLimit, edited, ...old } = projectOf(drawn);
  expect(openJob(emptyJob(), old)).toMatchObject({ files: [], inventory: [], choices: {}, failures: [], closeGaps: false, edited: false });
});

// ---- Reloading and closing ----

test('a reload brings the project back as it was, drawings and choices with it', async ({ page }) => {
  await page.goto('/');
  await expect(state(page)).toHaveText('');
  await drop(page).setInputFiles([{ name: 'parts.svg', mimeType: 'image/svg+xml', buffer: example }, svg('plate.svg', 90, 60, '<path id="mark" d="M10 10h20" fill="none" stroke="#f00"/>'),
    { name: 'broken.svg', mimeType: 'image/svg+xml', buffer: Buffer.from('<svg') }]);
  await expect(rows(page)).toHaveCount(5);
  await expect(state(page)).toHaveText('Not saved yet');
  await quantity(page, 'plate-1').fill('3');
  await page.getByLabel('Project name').fill('Lamp');
  await page.getByLabel('Time').fill('15');
  // The file that could not be read is said in an alert, so this waits for the layout itself.
  await button(page, 'Nest').click();
  await expect(page.locator('.summary')).toContainText('valid', { timeout: 90_000 });
  const part = page.locator('svg.sheet g.grip, svg.sheet [tabindex="0"]').first();
  await part.focus();
  await page.keyboard.press('ArrowRight');
  await expect(page.locator('.edit-status')).toHaveText('Edited layout: valid.');
  await page.keyboard.press('l');
  await expect(page.locator('.keep-note')).toHaveText('1 locked part stays in place.');
  const before = await projectIn(page);
  expect(before.edited).toBe(true);
  expect(before.locked).toHaveLength(1);

  await page.reload();
  await expect(news(page)).toHaveText('Your project is back as you left it.');
  await expect(rows(page)).toHaveCount(5);
  await expect(page.getByLabel('Project name')).toHaveValue('Lamp');
  await expect(page.getByLabel('Time')).toHaveValue('15');
  await expect(page.locator('.edit-status')).toHaveText('Edited layout: valid.');
  await expect(page.locator('.keep-note')).toHaveText('1 locked part stays in place.');
  await expect(page.getByRole('alert')).toContainText('broken.svg was not opened.');
  await expect(state(page)).toHaveText('Saved as a file');
  expect({ ...await projectIn(page), savedAt: '' }).toEqual({ ...before, savedAt: '' });

  // The drawings are at hand, so the mark of the plate can still be engraved.
  const marks = page.getByRole('group', { name: 'Engraving' });
  await marks.getByRole('button', { name: /^Engrave/ }).click();
  await expect(marks).toHaveCount(0);
  await expect(page.locator('.news .said')).toHaveCount(0);
  await expect(quantity(page, 'plate-1')).toHaveValue('3');
  await expect(state(page)).toHaveText('Changed since you saved');
});

test('the last change is kept when the page closes right after it', async ({ page, context }) => {
  await page.goto('/');
  await make(page, 'Lamp');
  await quantity(page, 'a-1').fill('17');
  await page.reload();
  await expect(quantity(page, 'a-1')).toHaveValue('17');
  // As a link leads away in the same tab, and Back returns.
  await page.goto('about:blank');
  await page.goBack();
  await expect(quantity(page, 'a-1')).toHaveValue('17');
  await quantity(page, 'a-1').fill('18');
  await page.close({ runBeforeUnload: true });
  const next = await context.newPage();
  await next.goto('/');
  await button(next, 'Open it').click();
  await expect(quantity(next, 'a-1')).toHaveValue('18');
});

/** A project file with three plates on two sheets: the first plate is locked, and the second sheet is cut. */
function threePlates() {
  const corners: [number, number][] = [[0, 0], [40, 0], [40, 30], [0, 30]];
  const plate: LibraryPart = Object.assign({ id: 'plate', source: 'plate.svg#1', polygon: { outer: corners, holes: [] }, holes: [], area_mm2: 1200,
    bounds_mm: [0, 0, 40, 30] as LibraryPart['bounds_mm'] },
  // The page has no use for the outline as it was drawn, but the engine has.
  { outer: { start: [0, 0], segments: [...corners.slice(1), [0, 0]].map((to) => ({ kind: 'line', to })) } });
  const margins = { left: 5, right: 5, top: 5, bottom: 5 };
  const project: Project = { version: 1, name: 'Lamp', savedAt: '2026-12-24T18:00:00Z', locked: ['plate#0'], cutSheets: ['sheet-1'],
    library: { version: 1, tolerance: 0.01, warnings: [], parts: [plate] },
    request: { parts: [{ id: 'plate', quantity: 3, rotations: { kind: 'free' }, allow_mirror: false, priority: 1 }],
      sheets: [{ width_mm: 120, height_mm: 60, count: null, margins_mm: margins, defects_mm: [] }], spacing_mm: 1, edge_spacing_mm: 1, mode: 'all' },
    result: { seed: 0, seconds: 1, repeatable: false, parts_in_holes: 0,
      layout: { version: 1, units: 'mm', sheets: [0, 1].map((k) => ({ id: `sheet-${k}`, stock_id: 'sheet-type-1' })),
        placements: [[0, 10], [0, 60], [1, 10]].map(([sheet, x], i) => ({ part_id: 'plate', copy_index: i, sheet_id: `sheet-${sheet}`,
          transform: { rotation_radians: 0, mirrored: false, translation: [x, 10] } })) },
      validation: { valid: true, violation_count: 0, violations: [], metrics: { sheets_used: 2, placed_parts: 3, requested_parts: 3,
        normalized_material: 2, utilization: 0.25, material_area: 14400, placed_area: 3600, placed_priority: 3 } } } };
  return { name: 'Lamp.zip', mimeType: 'application/zip', buffer: Buffer.from(zip([{ name: 'project.json', data: JSON.stringify(project) }])) };
}

test('what the database did not finish before the page closed is not lost', async ({ page }) => {
  // Until the reload no write to this database ends, as when the browser is busy with something else.
  await page.addInitScript(() => {
    if (sessionStorage.getItem('held')) return;
    sessionStorage.setItem('held', 'yes');
    IDBTransaction.prototype.commit = function () {
      const store = this.objectStore(this.objectStoreNames[0]);
      const wait = () => { store.get('nothing').onsuccess = wait; };
      wait();
    };
  });
  await page.goto('/');
  await openFile(page, threePlates());
  const isLamp = async () => {
    await expect(page.locator('.summary')).toContainText('3/3');
    await expect(page.locator('.sheet .mark.locked')).toHaveCount(2);
    await expect(page.getByLabel('sheet-1 is already cut')).toBeChecked();
  };
  await isLamp();
  await page.reload();
  await expect(news(page)).toHaveText('Your project is back as you left it.');
  await isLamp();
  // It is in the database now, and nothing is left where it waited.
  await expect.poll(() => page.evaluate(() => Object.keys(localStorage).filter((key) => key.startsWith('nestbolt.recent')))).toEqual([]);
  await page.reload();
  await isLamp();
});

test('a part that was moved just before the reload is checked after it', async ({ page }) => {
  // Until the reload no check gets an answer.
  await page.addInitScript(() => {
    if (sessionStorage.getItem('held')) return;
    sessionStorage.setItem('held', 'yes');
    const Engine = window.Worker;
    window.Worker = class extends Engine {
      postMessage(message: { type?: string }) { if (message.type !== 'validate') super.postMessage(message); }
    };
  });
  await page.goto('/');
  await openFile(page, threePlates());
  await page.getByRole('button', { name: 'plate #2', exact: true }).focus();
  await page.keyboard.press('ArrowLeft');
  const status = page.locator('.edit-status');
  const downloads = button(page, 'Download sheets not cut yet (ZIP)');
  await expect(status).toHaveText('Checking the edited layout…');
  await expect(downloads).toBeDisabled();
  await page.reload();
  await expect(status).toHaveText('Edited layout: valid.');
  await expect(downloads).toBeEnabled();
});

test('a new tab starts empty and offers the last project', async ({ page, context }) => {
  await page.goto('/');
  await expect(page.locator('.privacy')).toBeVisible();
  await make(page, 'Shade');
  await button(page, 'New').click();
  await make(page, 'Lamp');
  await page.close({ runBeforeUnload: true });

  const next = await context.newPage();
  await next.goto('/');
  await expect(news(next)).toContainText(/^“Lamp” from today at .*, 1 part, was not saved\./);
  await expect(rows(next)).toHaveCount(0);
  // Discarded, and brought back.
  await button(next, 'Discard').click();
  await expect(news(next)).toContainText('“Lamp” is discarded.');
  await expect(news(next)).toBeFocused();
  await button(next, 'Bring it back').click();
  await button(next, '1 more under Open').click();
  await expect(projectRow(next, 'Last projects', 'Shade')).toContainText('1 part · today at');
  await next.keyboard.press('Escape');
  await expect(button(next, 'Open')).toBeFocused();
  await button(next, 'Open it').click();
  await expect(rows(next)).toHaveCount(1);
  await expect(next.getByLabel('Project name')).toHaveValue('Lamp');
  await expect(state(next)).toHaveText('Not saved yet');

  // It is this tab's now: a third one offers only the other.
  const third = await context.newPage();
  await third.goto('/');
  await expect(news(third)).toContainText('“Shade”');
  await expect(button(third, 'Discard')).toBeVisible();
  await expect(third.getByRole('button', { name: /more under Open/ })).toHaveCount(0);
  // Whoever begins something else has answered.
  await third.getByLabel('Project name').fill('Hook');
  await expect(third.locator('.news .said')).toHaveCount(0);
});

test('a duplicated tab goes on with a copy, and each keeps its own', async ({ page, context }) => {
  await page.goto('/');
  await make(page, 'Lamp');
  await page.reload();
  await expect(rows(page)).toHaveCount(1);
  // A window opened by the page starts with a copy of its sessionStorage, as a duplicated tab does.
  const [twin] = await Promise.all([context.waitForEvent('page'), page.evaluate(() => { window.open('/'); })]);
  await expect(news(twin)).toHaveText('“Lamp” is open in another tab as well. This tab has a copy of its own.');
  await quantity(twin, 'a-1').fill('8');
  await quantity(page, 'a-1').fill('5');
  await twin.reload();
  await page.reload();
  await expect(quantity(twin, 'a-1')).toHaveValue('8');
  await expect(quantity(page, 'a-1')).toHaveValue('5');
  await expect(news(twin)).toHaveText('Your project is back as you left it.');
});

/** How many records the browser has of the projects that nobody saved: about them, of the work, and of the drawings. */
const records = (page: Page) => page.evaluate(() => new Promise<number[]>((resolve) => {
  const open = indexedDB.open('nestbolt-recent');
  open.onsuccess = () => {
    const stores = ['about', 'work', 'drawings'];
    const tx = open.result.transaction(stores);
    const counts = stores.map((store) => tx.objectStore(store).count());
    tx.oncomplete = () => { open.result.close(); resolve(counts.map((c) => c.result)); };
  };
}));

/** The drawings last opened, as the browser has them of the one project it keeps. */
const files = (page: Page) => page.evaluate(() => new Promise<string[]>((resolve) => {
  const open = indexedDB.open('nestbolt-recent');
  open.onsuccess = () => {
    const all = open.result.transaction('drawings').objectStore('drawings').getAll();
    all.onsuccess = () => { open.result.close(); resolve(all.result.flat(2).flatMap((v) => (typeof v?.text === 'string' ? [v.name] : []))); };
  };
}));

test('where tabs know nothing of each other, a project does not get the drawings of another tab', async ({ context }) => {
  // As on a page that is not served securely.
  await context.addInitScript(() => Object.defineProperty(Navigator.prototype, 'locks', { value: undefined }));
  const one = await context.newPage();
  await one.goto('/');
  await make(one, 'Lamp');
  // Thrown away in another tab, it is still on the page here.
  const other = await context.newPage();
  await other.goto('/');
  await button(other, 'Discard').click();
  await expect(news(other)).toContainText('“Lamp” is discarded.');
  expect(await records(one)).toEqual([0, 0, 0]);
  await quantity(one, 'a-1').fill('5');
  await expect.poll(() => records(one)).toEqual([1, 1, 1]);
  await one.reload();
  await expect(quantity(one, 'a-1')).toHaveValue('5');
  // Both tabs have it, and the other one goes on with one more drawing.
  await other.reload();
  await button(other, 'Open it').click();
  await expect(rows(other)).toHaveCount(1);
  await drop(other).setInputFiles(svg('b.svg', 70, 20));
  await expect(rows(other)).toHaveCount(2);
  await expect.poll(() => files(one)).toEqual(['a.svg', 'b.svg']);
  await quantity(one, 'a-1').fill('6');
  await expect.poll(() => files(one)).toEqual(['a.svg']);
  await one.reload();
  await expect(quantity(one, 'a-1')).toHaveValue('6');
  await expect(rows(one)).toHaveCount(1);
});

test('Undo to a project that another tab has opened gives a copy', async ({ page, context }) => {
  await page.goto('/');
  await make(page, 'Lamp');
  await button(page, 'New').click();
  const other = await context.newPage();
  await other.goto('/');
  await button(other, 'Open it').click();
  await expect(rows(other)).toHaveCount(1);
  await button(page, 'Undo').click();
  await expect(news(page)).toHaveText('“Lamp” is open in another tab as well. This tab has a copy of its own.');
  await quantity(page, 'a-1').fill('5');
  await quantity(other, 'a-1').fill('8');
  await other.reload();
  await page.reload();
  await expect(quantity(page, 'a-1')).toHaveValue('5');
  await expect(quantity(other, 'a-1')).toHaveValue('8');
});

test('a search that runs when the page closes loses only the search', async ({ page }) => {
  await page.goto('/');
  await make(page, 'Lamp');
  await quantity(page, 'a-1').fill('40');
  await page.getByLabel('Time').fill('60');
  await button(page, 'Nest').click();
  await expect(page.locator('.pending, .live').first()).toBeVisible();
  await page.reload();
  await expect(news(page)).toHaveText('Your project is back as you left it. The search ended with the page: press Nest to start it again.');
  await expect(quantity(page, 'a-1')).toHaveValue('40');
  await expect(button(page, 'Nest')).toBeEnabled();
});

test('a typed list that is not used yet survives a reload, and New with Undo', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Type sizes or paste a list…' }).click();
  await page.keyboard.type('Shelf 300x120 x4');
  await page.keyboard.press('Escape');
  await expect(page.locator('.lists')).toContainText('Typed sizes: not used yet');
  await page.reload();
  await expect(page.locator('.lists')).toContainText('Typed sizes: not used yet');
  await button(page, 'New').click();
  await expect(page.locator('.lists')).not.toContainText('Typed sizes');
  await button(page, 'Go back to it').click();
  await page.getByRole('button', { name: 'Open Typed sizes' }).click();
  await expect(page.getByRole('dialog').getByRole('textbox').first()).toHaveValue('Shelf 300x120 x4');
});

test('in the window of LightBurn nothing comes back by itself, and it is found under Open', async ({ browser, baseURL }) => {
  const context = await browser.newContext({ baseURL, userAgent: 'Mozilla/5.0 LightBurn/2.3.00' });
  try {
    const page = await context.newPage();
    await page.goto('/');
    await make(page, 'Lamp');
    await page.reload();
    await expect(page.locator('.privacy')).toBeVisible();
    await expect(rows(page)).toHaveCount(0);
    await button(page, 'Open').click();
    await projectRow(page, 'Last projects', 'Lamp').locator('.project-row').click();
    await expect(rows(page)).toHaveCount(1);
  } finally { await context.close(); }
});

/** A disk that is full: the browser gives up on a write only as it ends, once it has taken everything. */
const fullDisk = (page: Page, drawingsOnly: boolean) => page.addInitScript((drawingsOnly) => {
  const refused = new WeakSet<IDBTransaction>();
  const put = IDBObjectStore.prototype.put;
  IDBObjectStore.prototype.put = function (...args: Parameters<typeof put>) {
    if (!drawingsOnly || (this.name === 'drawings' && JSON.stringify(args[0]).includes('<svg'))) refused.add(this.transaction);
    return put.apply(this, args);
  };
  const commit = IDBTransaction.prototype.commit;
  IDBTransaction.prototype.commit = function () { if (refused.has(this)) this.abort(); else commit.call(this); };
}, drawingsOnly);

test('a browser that stores nothing says so once, and the app works', async ({ page }) => {
  await fullDisk(page, false);
  await page.goto('/');
  await make(page, 'Lamp');
  await expect(news(page)).toContainText('This browser cannot keep your project: it is gone when you close this tab.');
  // It stays through the next changes, until something was done about it.
  await quantity(page, 'a-1').fill('3');
  await expect(news(page)).toContainText('cannot keep your project');
  const [file] = await Promise.all([page.waitForEvent('download'), news(page).getByRole('button', { name: 'Save as a file' }).click()]);
  expect(file.suggestedFilename()).toBe('Lamp.zip');
  await expect(page.locator('.privacy')).toBeVisible();
  await quantity(page, 'a-1').fill('4');
  await expect(state(page)).toHaveText('Changed since you saved');
  // Longer than the pause before a change is written down.
  await page.waitForTimeout(1500);
  await expect(page.locator('.privacy')).toBeVisible();
  await expect(quantity(page, 'a-1')).toHaveValue('4');
});

test('drawings that the browser has no room for are left out, and it says so', async ({ page }) => {
  await fullDisk(page, true);
  await page.goto('/');
  await make(page, 'Lamp');
  await page.reload();
  await expect(news(page)).toHaveText('Your project is back as you left it. Its drawings are too large to keep with it: to change their layers or units, open them again.');
  await expect(rows(page)).toHaveCount(1);
  await expect(page.getByRole('button', { name: 'Apply import options' })).toHaveCount(0);
});

test('a kept project that this copy of the app cannot show does not keep it from starting', async ({ page }) => {
  await page.goto('/');
  await make(page, 'Lamp');
  await page.reload();
  await expect(rows(page)).toHaveCount(1);
  await page.evaluate(() => new Promise<void>((resolve, reject) => {
    const open = indexedDB.open('nestbolt-recent');
    open.onsuccess = () => {
      const store = open.result.transaction('work', 'readwrite').objectStore('work');
      const keys = store.getAllKeys();
      keys.onsuccess = () => { store.put({ job: { request: 'from another time', boards: [] }, typed: [] }, keys.result[0]); };
      store.transaction.oncomplete = () => { open.result.close(); resolve(); };
      store.transaction.onabort = reject;
    };
  }));
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Parts' })).toBeVisible();
  await make(page, 'Hook');
});

// ---- New, Open and the examples ----

test('a project that was not saved is found again after New, Open and an example', async ({ page }) => {
  await page.goto('/');
  await make(page, 'Lamp');
  await button(page, 'New').click();
  await expect(news(page)).toContainText('“Lamp” was not saved. You find it under Open.');
  await button(page, 'Go back to it').click();
  await expect(rows(page)).toHaveCount(1);
  await expect(page.locator('.news .said')).toHaveCount(0);

  // A saved one is among the saved projects, so there is nothing to say.
  await button(page, 'Save').click();
  await expect(state(page)).toHaveText('Saved');
  await button(page, 'New').click();
  await expect(page.locator('.privacy')).toBeVisible();
  await button(page, 'Open').click();
  await expect(projectRow(page, 'Saved in this browser', 'Lamp')).toContainText('1 part · today at');
  await expect(page.getByRole('region', { name: 'Last projects' })).toHaveCount(0);
  await projectRow(page, 'Saved in this browser', 'Lamp').locator('.project-row').click();
  await expect(page.locator('#open-list')).toHaveCount(0);
  await expect(button(page, 'Open')).toBeFocused();
  await quantity(page, 'a-1').fill('9');
  await expect(state(page)).toHaveText('Changed since you saved');

  // An example starts at once, and what was changed can be had back while it is nested.
  await button(page, 'New').click();
  await expect(news(page)).toContainText('“Lamp” has changes that were not saved. You find it under Open.');
  await make(page, 'Hook');
  await button(page, 'Undo').click();
  await button(page, 'Undo').click();
  await page.getByRole('button', { name: 'Try an example: a mechanical kit' }).click();
  await expect(page.locator('canvas.live-sheet').first()).toBeVisible({ timeout: 60_000 });
  await expect(state(page)).toHaveText('');
  await page.getByRole('button', { name: 'Stop and use this layout' }).click();
  await expect(page.locator('.summary')).toContainText('138/138', { timeout: 60_000 });
  await expect(state(page)).toHaveText('');

  // The example is nobody's work: it is not kept when it is replaced.
  await button(page, 'New').click();
  await expect(page.locator('.privacy')).toBeVisible();
  await button(page, 'Open').click();
  const last = page.getByRole('region', { name: 'Last projects' });
  await expect(last.locator('.project-row strong')).toHaveText(['Lamp']);
  await expect(projectRow(page, 'Last projects', 'Lamp')).toContainText('changed since you saved');
  await projectRow(page, 'Last projects', 'Lamp').locator('.project-row').click();
  await expect(quantity(page, 'a-1')).toHaveValue('9');
  await expect(state(page)).toHaveText('Changed since you saved');
});

test('going back from an example that is being nested ends its search', async ({ page }) => {
  await page.goto('/');
  // Without parts there are examples to choose from; what was typed is not saved all the same.
  await page.getByRole('button', { name: 'Type sizes or paste a list…' }).click();
  await page.keyboard.type('Shelf 300x120 x4');
  await page.keyboard.press('Escape');
  await page.getByLabel('Project name').fill('Shelves');
  await page.getByRole('button', { name: 'Try an example: a mechanical kit' }).click();
  await expect(news(page)).toContainText('“Shelves” was not saved.', { timeout: 60_000 });
  await button(page, 'Go back to it').click();
  await expect(rows(page)).toHaveCount(0);
  await expect(page.getByLabel('Project name')).toHaveValue('Shelves');
  await expect(page.locator('.lists')).toContainText('Typed sizes: not used yet');
  await expect(button(page, 'Cancel')).toHaveCount(0);
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('ten projects that were not saved are kept, and all of them can be forgotten', async ({ page }) => {
  await page.goto('/');
  await drop(page).setInputFiles(svg('a.svg', 40, 30));
  await expect(rows(page)).toHaveCount(1);
  const name = page.getByLabel('Project name');
  await name.fill('No 1');
  const file = await saveAsFile(page);
  for (let i = 2; i <= 12; i++) {
    await openFile(page, file);
    await expect(name).toHaveValue('No 1');
    await name.fill(`No ${i}`);
  }
  await button(page, 'New').click();
  await expect(news(page)).toContainText('“No 12” has changes');
  await button(page, 'Open').click();
  const last = page.getByRole('region', { name: 'Last projects' });
  await expect(last.locator('.project-row strong')).toHaveText(Array.from({ length: 10 }, (_, i) => `No ${12 - i}`));

  // One goes, and comes back to its place.
  await last.getByRole('button', { name: 'Discard No 9', exact: true }).click();
  await expect(last).toContainText('“No 9” is discarded.');
  await expect(last.getByRole('button', { name: 'Bring it back: No 9' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(last.locator('.project-row strong')).toHaveText(Array.from({ length: 10 }, (_, i) => `No ${12 - i}`));

  await last.getByRole('button', { name: 'Forget all last projects' }).click();
  await last.getByRole('button', { name: 'Forget them' }).click();
  await expect(last).toHaveCount(0);
  await expect(button(page, 'Open')).toBeFocused();
  expect(await records(page)).toEqual([0, 0, 0]);
});

// ---- Saving ----

test('Save says that it saved, and the state follows every change and Undo', async ({ page }) => {
  await page.goto('/');
  await make(page, 'Lamp');
  await expect(state(page)).toHaveText('Not saved yet');
  await button(page, 'Save').click();
  await expect(state(page)).toHaveText('Saved');
  await expect(page.locator('.just-saved')).toHaveCount(1);
  await quantity(page, 'a-1').fill('5');
  await expect(state(page)).toHaveText('Changed since you saved');
  await quantity(page, 'a-1').blur();
  await button(page, 'Undo').click();
  await expect(state(page)).toHaveText('Saved');
  await button(page, 'Redo').click();
  await expect(state(page)).toHaveText('Changed since you saved');
  await page.keyboard.press('Control+s');
  await expect(state(page)).toHaveText('Saved');
  // After a reload the page still knows.
  await page.reload();
  await expect(quantity(page, 'a-1')).toHaveValue('5');
  await expect(state(page)).toHaveText('Saved');
  await page.getByLabel('Part spacing').fill('4');
  await expect(state(page)).toHaveText('Changed since you saved');
});

test('Save under the name of another project asks: replace it, or keep both', async ({ page }) => {
  await page.goto('/');
  await make(page, '4711');
  await button(page, 'Save').click();
  await expect(state(page)).toHaveText('Saved');
  // The same project again asks nothing.
  await quantity(page, 'a-1').fill('2');
  await button(page, 'Save').click();
  await expect(state(page)).toHaveText('Saved');

  await button(page, 'New').click();
  await make(page, '4711', svg('b.svg', 70, 20));
  await button(page, 'Save').click();
  await expect(news(page)).toContainText(/^“4711” is the name of another saved project, from today at .* with 1 part\./);
  await expect(state(page)).toHaveText('Not saved yet');
  await button(page, 'Keep both').click();
  await expect(news(page)).toHaveText('Saved as “4711 2”.');
  await expect(page.getByLabel('Project name')).toHaveValue('4711 2');
  await expect(state(page)).toHaveText('Saved');
  await openSaved(page, '4711');
  await expect(quantity(page, 'a-1')).toHaveValue('2');

  await button(page, 'New').click();
  await make(page, '4711 2', svg('c.svg', 20, 20));
  await button(page, 'Save').click();
  await button(page, 'Replace it').click();
  await expect(state(page)).toHaveText('Saved');
  await expect(page.locator('.asked')).toHaveCount(0);
  await button(page, 'New').click();
  await openSaved(page, '4711 2');
  await expect(quantity(page, 'c-1')).toHaveValue('1');
  // Without a name it is saved as what it is called.
  await button(page, 'New').click();
  await make(page, '  ');
  await button(page, 'Save').click();
  await expect(page.getByLabel('Project name')).toHaveValue('Untitled project');
});

test('what another tab saves or deletes changes what is said here', async ({ page, context }) => {
  await page.goto('/');
  await make(page, 'Lamp');
  await button(page, 'Save').click();
  await expect(state(page)).toHaveText('Saved');
  const other = await context.newPage();
  await other.goto('/');
  await openSaved(other, 'Lamp');
  await quantity(other, 'a-1').fill('6');
  await button(other, 'Save').click();
  await expect(state(other)).toHaveText('Saved');
  // What this tab has is not what is saved now, and it would replace that.
  await expect(state(page)).toHaveText('Not saved yet');
  await button(page, 'Save').click();
  await expect(news(page)).toContainText('“Lamp” is the name of another saved project');
});

test('a deleted project can be brought back', async ({ page }) => {
  await page.goto('/');
  await make(page, 'Lamp');
  await button(page, 'Save').click();
  await expect(state(page)).toHaveText('Saved');
  await button(page, 'Open').click();
  const saved = page.getByRole('region', { name: 'Saved in this browser' });
  await saved.getByRole('button', { name: 'Delete Lamp' }).click();
  await expect(saved).toContainText('“Lamp” is deleted.');
  // The one on the page is not saved any more.
  await expect(state(page)).toHaveText('Not saved yet');
  await expect(saved.getByRole('button', { name: 'Bring it back: Lamp' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(saved.locator('.project-row strong')).toHaveText(['Lamp']);
  await expect(state(page)).toHaveText('Saved');
  await saved.getByRole('button', { name: 'Delete Lamp' }).click();
  await expect(saved).toContainText('“Lamp” is deleted.');
  await page.reload();
  await expect(state(page)).toHaveText('Not saved yet');
  await button(page, 'Open').click();
  await expect(saved).toContainText('Nothing yet.');
});

test('a project file is saved and opened, and another file is refused by name', async ({ page }) => {
  await page.goto('/');
  await make(page, 'Lamp');
  const path = await saveAsFile(page);
  await expect(state(page)).toHaveText('Saved as a file');
  await button(page, 'New').click();
  // It is in a file, so nothing needs saying; but whether the file is still there nobody knows, so it is kept.
  await expect(page.locator('.privacy')).toBeVisible();
  await button(page, 'Open').click();
  await expect(projectRow(page, 'Last projects', 'Lamp')).toContainText('saved as a file');
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), button(page, 'A project file…').click()]);
  await chooser.setFiles(path);
  await expect(rows(page)).toHaveCount(1);
  await expect(state(page)).toHaveText('Saved as a file');
  for (const [name, content] of [['notes.zip', 'no ZIP'], ['other.zip', '']]) {
    await openFile(page, { name, mimeType: 'application/zip', buffer: Buffer.from(content) });
    await expect(page.getByRole('alert')).toContainText(`${name} is not a Nestbolt project.`);
    await expect(rows(page)).toHaveCount(1);
  }
  // Dropped anywhere on the page it opens as well.
  await button(page, 'New').click();
  await expect(rows(page)).toHaveCount(0);
  const dropped = await page.evaluateHandle((bytes) => {
    const data = new DataTransfer();
    data.items.add(new File([Uint8Array.from(atob(bytes), (c) => c.charCodeAt(0))], 'Lamp.zip'));
    return data;
  }, readFileSync(path, 'base64'));
  await page.locator('.results').dispatchEvent('drop', { dataTransfer: dropped });
  await expect(rows(page)).toHaveCount(1);
  await expect(page.getByLabel('Project name')).toHaveValue('Lamp');
});

test('on a phone the header takes two lines, and the page does not move sideways', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await make(page, 'Order 4711 for Lindholm, second half');
  await button(page, 'Save').click();
  await expect(state(page)).toHaveText('Saved');
  await quantity(page, 'a-1').fill('5');
  await expect(state(page)).toHaveText('Changed since you saved');
  const header = (await page.locator('header').boundingBox())!;
  expect(header.height).toBeLessThan(100);
  for (const name of ['New', 'Open', 'Save', 'Save as a file']) expect((await button(page, name).boundingBox())!.height, name).toBeGreaterThanOrEqual(32);
  await button(page, 'Open').click();
  const list = (await page.locator('#open-list').boundingBox())!;
  expect(list.x).toBeGreaterThanOrEqual(0);
  expect(list.x + list.width).toBeLessThanOrEqual(390);
});
