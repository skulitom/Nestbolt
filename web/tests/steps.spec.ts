import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { fileURLToPath } from 'node:url';
import { nest } from './nest.js';

// What the hosted app tells its visit counter (docs/PRIVACY.md): that a step happened, and nothing about it but the file
// type of a drawing that did not open. A fault that the app caught reaches the page like one that nobody caught.
type Counted = Window & { heard: unknown[][]; faults: string[]; countStep?: (...said: unknown[]) => void };
const listen = (page: Page) => page.addInitScript(() => {
  const w = window as unknown as Counted;
  w.heard = [];
  w.countStep = (...said) => { w.heard.push(said); };
  w.faults = [];
  // A built file's name ends in 8 characters of its own, which can contain a dash.
  addEventListener('error', (e) => { w.faults.push(`${e.error?.name} ${/([\w-]+)-[\w-]{8}\.js/.exec(e.error?.stack ?? '')?.[1]}`); });
});
const faults = (page: Page) => page.evaluate(() => (window as unknown as Counted).faults);
const heard = (page: Page) => page.evaluate(() => (window as unknown as Counted).heard);
const drawing = (body: string) => Buffer.from(
  `<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="100mm" viewBox="0 0 200 100">${body}</svg>`);
const give = (page: Page, name: string, body: string) =>
  page.locator('.drop input[type=file]').setInputFiles({ name, mimeType: 'image/svg+xml', buffer: drawing(body) });
const saveSvg = async (page: Page) => {
  const saved = page.waitForEvent('download');
  await page.locator('.results').getByRole('button', { name: 'SVG', exact: true }).first().click();
  await saved;
};
// Nest is off from the press until the import ends, so what follows is said after it.
const applyOptions = async (page: Page) => {
  const apply = page.getByRole('button', { name: 'Apply import options' });
  if (!await apply.isVisible()) await page.locator('.import-channels > summary').first().click();
  await apply.click();
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeEnabled();
};

test('the visit counter hears four steps and never what was in them', { tag: '@deploy' }, async ({ page }) => {
  await listen(page);
  await page.goto('/');
  await give(page, 'secret-plate.svg', '<rect width="120" height="50"/>');
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  expect(await heard(page)).toEqual([['drawing_opened']]);
  await nest(page);
  expect(await heard(page)).toEqual([['drawing_opened'], ['nest_finished']]);
  await saveSvg(page);
  await expect.poll(() => heard(page)).toEqual([['drawing_opened'], ['nest_finished'], ['file_downloaded']]);
  // Its options applied again: the same drawing, not another one opened.
  await applyOptions(page);
  await expect(page.locator('.results figure')).toHaveCount(0);
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  expect(await heard(page)).toHaveLength(3);
});

test('options applied on one board do not open the drawing on another', async ({ page }) => {
  await listen(page);
  await page.goto('/');
  const dxf = (layer: string) => Buffer.from(['0', 'SECTION', '2', 'ENTITIES', '0', 'LWPOLYLINE', '8', layer, '90', '4', '70', '1',
    '10', '0', '20', '0', '10', '80', '20', '0', '10', '80', '20', '40', '10', '0', '20', '40', '0', 'ENDSEC', '0', 'EOF', ''].join('\n'));
  await page.locator('.drop input[type=file]').setInputFiles([
    { name: 'a.dxf', mimeType: 'image/vnd.dxf', buffer: dxf('PLY6') }, { name: 'b.dxf', mimeType: 'image/vnd.dxf', buffer: dxf('PLY18') }]);
  await expect(page.locator('table.parts tbody tr')).toHaveCount(2);
  await page.getByRole('group', { name: 'Boards' }).getByRole('button', { name: 'Nest each layer on its own sheets' }).click();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await applyOptions(page);
  expect(await heard(page)).toEqual([['drawing_opened']]);
});

test('of a drawing that does not open only the file type is said, once for each time it is opened', async ({ page }) => {
  await listen(page);
  await page.goto('/');
  const file = (name: string) => ({ name, mimeType: 'application/octet-stream', buffer: Buffer.from('not a drawing') });
  await page.locator('.drop input[type=file]').setInputFiles([file('secret.DXF'), file('secret.svg'), file('secret.secret')]);
  await expect.poll(() => heard(page)).toEqual([['drawing_unreadable', 'dxf'], ['drawing_unreadable', 'svg'], ['drawing_unreadable', 'other']]);
  // What is wrong with a drawing is not a fault of the app.
  expect(await faults(page)).toEqual([]);
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(file('secret.lbrn2'));
  await expect.poll(() => heard(page)).toEqual([['drawing_unreadable', 'lbrn2']]);
  expect(await faults(page)).toEqual([]);
});

test('a fault in the page, in the engine and in its loading is reported, and the app still says what went wrong', async ({ page }) => {
  await listen(page);
  await page.goto('/');
  await page.evaluate(() => {
    const read = File.prototype.arrayBuffer;
    File.prototype.arrayBuffer = function () { File.prototype.arrayBuffer = read; throw new TypeError('secret'); };
  });
  await give(page, 'plate.svg', '<rect width="120" height="50"/>');
  await expect.poll(() => faults(page)).toEqual(['TypeError engine']);
  await expect(page.getByText('secret').first()).toBeVisible();

  // The engine stops inside its WebAssembly.
  const trap = `const { instance } = await WebAssembly.instantiate(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0, 1, 4, 1, 96, 0, 0, 3, 2, 1, 0, 7, 7, 1, 3, 114, 117, 110, 0, 0, 10, 5, 1, 3, 0, 0, 11])); instance.exports.run();`;
  await page.route(/\/worker-[\w-]+\.js$/, async (route) => {
    const engine = await route.fetch(), code = await engine.text();
    expect(code).toContain('case"decode":');
    await route.fulfill({ response: engine, body: code.replace('case"decode":', `case"decode":${trap}`) });
  });
  await page.goto('/');
  await give(page, 'plate.svg', '<rect width="120" height="50"/>');
  await expect.poll(() => faults(page)).toEqual(['RuntimeError worker']);

  // A page left open while a new version is published asks for a file that is gone.
  await page.unroute(/\/worker-[\w-]+\.js$/);
  await page.route(/\/worker-[\w-]+\.js$/, (route) => route.fulfill({ status: 404, body: '' }));
  await page.goto('/');
  await give(page, 'plate.svg', '<rect width="120" height="50"/>');
  await expect.poll(() => faults(page)).toEqual(['LoadError engine']);
  await expect(page.getByText('The engine did not load.').first()).toBeVisible();
  await page.unroute(/\/worker-[\w-]+\.js$/);
  await page.route(/\.wasm$/, (route) => route.fulfill({ status: 404, body: '' }));
  await page.goto('/');
  await give(page, 'plate.svg', '<rect width="120" height="50"/>');
  await expect.poll(() => faults(page).then((all) => all[0])).toBe('LoadError worker');
});

test('an engine whose download breaks off is fetched again, at once and at the next try', async ({ page }) => {
  await listen(page);
  const requests: string[] = [];
  let broken = 1;
  await page.route(/\.wasm$/, (route) => { requests.push(route.request().url()); return broken-- > 0 ? route.abort() : route.continue(); });
  await page.goto('/');
  await give(page, 'plate.svg', '<rect width="120" height="50"/>');
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  expect(requests).toHaveLength(2);
  expect(await faults(page)).toEqual([]);

  broken = 2;
  await page.goto('/');
  await give(page, 'plate.svg', '<rect width="120" height="50"/>');
  await expect(page.getByRole('alert')).toContainText('The engine did not load. Check the connection and try again.');
  // Firefox names no file for a download that broke off.
  expect((await faults(page)).map((fault) => fault.split(' ')[0])).toEqual(['LoadError']);
  // The connection is back: the same page opens the drawing without a reload.
  await expect(async () => {
    await give(page, 'plate.svg', '<rect width="120" height="50"/>');
    await expect(page.locator('table.parts tbody tr')).toHaveCount(1, { timeout: 3000 });
  }).toPass();
  await expect(page.getByRole('alert')).toHaveCount(0);

  // Without a connection many drawings fail at once, not one by one, and say so once.
  broken = 1000; requests.length = 0;
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(Array.from({ length: 30 }, (_, i) =>
    ({ name: `plate${i}.svg`, mimeType: 'image/svg+xml', buffer: drawing('<rect width="120" height="50"/>') })));
  await expect(page.getByText(/^plate29\.svg was not opened\./)).toBeVisible({ timeout: 10_000 });
  expect(requests).toHaveLength(2);
  expect(await faults(page)).toHaveLength(1);
});

test('a search engine that does not load keeps nothing back from the layout that the others found', async ({ page }) => {
  await page.addInitScript(() => Object.defineProperty(navigator, 'hardwareConcurrency', { get: () => 4 })); // Three engines search.
  await page.goto('/');
  await give(page, 'plate.svg', '<rect width="120" height="50"/>');
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  let asked = 0;
  await page.route(/\.wasm$/, async (route) => {
    const turn = ++asked;
    if (turn === 1) return route.abort();
    if (turn < 4) return route.continue();
    // The others have ended, so the layout is there at the very moment that this engine gives up.
    await new Promise((done) => setTimeout(done, 4000));
    return route.abort();
  });
  await page.getByLabel('Time').fill('1');
  await page.getByText('Advanced', { exact: true }).click();
  await page.getByLabel('Repeatable', { exact: true }).check(); // A timed search would end without that engine.
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.getByText('Cut summary & quote')).toBeVisible({ timeout: 20_000 });
  expect(asked).toBeGreaterThanOrEqual(4); // 5 where an engine starts late.
});

test('an engine that has no room in memory says so, and not that the connection is at fault', async ({ page }) => {
  await listen(page);
  await page.route(/\/worker-[\w-]+\.js$/, async (route) => {
    const worker = await route.fetch();
    await route.fulfill({ response: worker, body: `WebAssembly.instantiateStreaming = WebAssembly.instantiate = async () => { throw new RangeError('no room'); };\n${await worker.text()}` });
  });
  await page.goto('/');
  await give(page, 'plate.svg', '<rect width="120" height="50"/>');
  await expect(page.getByRole('alert')).toContainText('RangeError: no room');
  await expect(page.getByRole('alert')).not.toContainText('connection');
});

test('a choice of rotations holds on a page that the browser has translated', async ({ page }) => {
  await listen(page);
  await page.goto('/');
  await give(page, 'plate.svg', '<rect width="120" height="50"/>');
  const rotations = page.getByLabel('Rotations of plate-1');
  await expect(rotations).toBeVisible();
  const words = await rotations.locator('option').allTextContents();
  // A browser's translation changes the words in place.
  await rotations.evaluate((select) => { for (const o of (select as HTMLSelectElement).options) o.firstChild!.nodeValue = `译 ${o.index}`; });
  await rotations.selectOption({ index: words.length - 1 });
  await expect(rotations).toHaveValue(words.at(-1)!);
  await rotations.selectOption({ index: 0 });
  await expect(rotations).toHaveValue(words[0]);
  expect(await faults(page)).toEqual([]);
});

test('a fault while a ZIP is made is reported, also when its engine or worker does not load', async ({ page }) => {
  await listen(page);
  await page.goto('/');
  await give(page, 'plate.svg', '<rect width="120" height="50"/>');
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await nest(page);
  const download = page.getByRole('button', { name: 'Project ZIP', exact: true });
  await page.route(/\.wasm$/, (route) => route.fulfill({ status: 404, body: '' }));
  await download.click();
  await expect.poll(() => faults(page)).toEqual(['LoadError archive-worker']);
  await page.getByRole('button', { name: 'Back to job' }).click();
  await page.route(/\/archive-worker-[\w-]+\.js$/, (route) => route.fulfill({ contentType: 'text/javascript', status: 404, body: '' }));
  await download.click();
  await expect.poll(() => faults(page)).toEqual(['LoadError archive-worker', 'LoadError engine']);
});

test('a drawing counts once it opens, also after a repair, and a LightBurn project counts too', async ({ page }) => {
  await listen(page);
  await page.goto('/');
  await give(page, 'gap.svg', '<path d="M0 0H100V50H0V0.5" fill="none" stroke="#000"/>');
  const repair = page.getByRole('button', { name: /^Close gaps up to .* and import again$/ });
  await expect(repair).toBeVisible();
  expect(await heard(page)).toEqual([['drawing_unreadable', 'svg']]);
  await repair.click();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  expect(await heard(page)).toEqual([['drawing_unreadable', 'svg'], ['drawing_opened']]);
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(fileURLToPath(new URL('../../crates/core/tests/fixtures/roundtrip.lbrn2', import.meta.url)));
  await expect(page.locator('table.parts tbody tr').first()).toBeVisible();
  expect(await heard(page)).toEqual([['drawing_opened']]);
});

test('an example nests in one click and counts as an example, and the app works with no counter or a broken one', async ({ page }) => {
  await listen(page);
  await page.goto('/');
  await page.getByRole('button', { name: 'Try an example: two finger-jointed boxes' }).click();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(6);
  await expect.poll(() => heard(page), { timeout: 90_000 }).toEqual([['example_opened'], ['nest_finished']]);
  await expect(page.locator('.summary')).toContainText('12/12');
  await expect(page.locator('.summary')).toContainText('valid');
  await page.evaluate(() => { delete (window as unknown as Counted).countStep; });
  await saveSvg(page);
  await page.evaluate(() => { (window as unknown as Counted).countStep = () => { throw new Error('broken counter'); }; });
  await saveSvg(page);
  await expect(page.getByRole('alert')).toHaveCount(0);
});
