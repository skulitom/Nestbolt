import { expect, test as base, type Page } from '@playwright/test';
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { nest } from './nest.js';
import { openDxfFolder } from './open-folder.js';
import { zipEntry, zipNames } from './zip-entry.js';
import { cutBoxes } from './count.js';
import { checkBatch, workshopDrawings } from './usb-job.js';

// The browser app as one HTML file (offline/, vite.offline.config.ts), opened from disk as its users open it.
const file = new URL('../../target/offline-app/nestbolt-app.html', import.meta.url);
const repository = (path: string) => fileURLToPath(new URL(`../../${path}`, import.meta.url));

/** Every request a page makes that is not to the file itself, a data: address or a blob: address. */
const test = base.extend<{ requests: string[] }>({
  requests: [async ({ page }, use) => {
    const requests: string[] = [];
    page.on('request', (request) => { if (!/^(file|data|blob):/.test(request.url())) requests.push(request.url()); });
    await use(requests);
    expect(requests).toEqual([]);
  }, { auto: true }],
});

// Firefox as people have it: Playwright's treats all files on disk as one site.
test.use({ launchOptions: { firefoxUserPrefs: { 'security.fileuri.strict_origin_policy': true } } });

async function start(page: Page, address = file.href) {
  if (!existsSync(file)) throw new Error('build the file first: python scripts/build_web.py --offline');
  await page.goto(address);
  await expect(page.locator('.app header h1')).toHaveText('Nestbolt');
}

async function save(page: Page, button: string) {
  const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: button, exact: true }).first().click()]);
  return { name: download.suggestedFilename(), path: await download.path() };
}

/** One closed outline in a DXF file of its own, in millimetres. */
const plate = (points: number[][]) => Buffer.from(['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC',
  '0', 'SECTION', '2', 'ENTITIES', '0', 'LWPOLYLINE', '8', 'CUT', '90', String(points.length), '70', '1',
  ...points.flatMap(([x, y]) => ['10', String(x), '20', String(y)]), '0', 'ENDSEC', '0', 'EOF', ''].join('\n'));

test.describe('with no network', () => {
  test.use({ offline: true });

  for (const fallback of [false, true]) {
    test(`checks the exact embedded engine ${fallback ? 'without Uint8Array.fromBase64' : 'on startup'}`, async ({ page }) => {
      await page.addInitScript((fallback) => {
        if (fallback) Object.defineProperty(Uint8Array, 'fromBase64', { value: undefined, configurable: true });
        const validate = WebAssembly.validate;
        WebAssembly.validate = (bytes) => {
          const expected = atob(document.getElementById('engine')!.textContent!);
          const same = bytes instanceof Uint8Array && bytes.length === expected.length &&
            bytes.every((value, i) => value === expected.charCodeAt(i));
          document.documentElement.dataset.checkedEngine = String(same);
          return validate(bytes);
        };
      }, fallback);
      await start(page);
      await expect(page.locator('html')).toHaveAttribute('data-checked-engine', 'true');
      // Both workers get the same initial engine message. The archive of an
      // unnested job must handle it even though it needs no geometry engine.
      await page.locator('.drop input[type=file]').setInputFiles({
        name: 'plate.dxf', mimeType: 'image/vnd.dxf', buffer: plate([[0, 0], [20, 0], [20, 10], [0, 10]]),
      });
      await expect(page.locator('table.parts tbody tr')).toHaveCount(1, { timeout: 30_000 });
      const file = await save(page, 'Project ZIP');
      expect(zipNames(file.path)).toEqual(['project.json']);
      expect(JSON.parse(zipEntry(file.path, 'project.json')).library.parts).toHaveLength(1);
    });
  }

  test('one batch of 24 DXFs, drag and turn one L, then verify all the exported cuts', async ({ page }, info) => {
    await page.setViewportSize({ width: 1440, height: 960 });
    await start(page);
    const files = workshopDrawings(info.outputPath('Nestbolt drawings'));
    const [picker] = await Promise.all([page.waitForEvent('filechooser'), page.getByRole('button', { name: 'Choose files' }).click()]);
    expect(picker.isMultiple()).toBe(true);
    await picker.setFiles(files);
    await checkBatch(page);
  });

  test('a 20-drawing order matches the actual DXFs by design, including a revision after cutting', async ({ page }, info) => {
    await start(page);
    const designs = Array.from({ length: 20 }, (_, i) => ({
      name: `Strip ${i + 1}.dxf`, w: 24 + i, quantity: 1 + i % 4, added: i === 0 || i === 7 ? 2 : i === 19 ? 1 : 0,
    }));
    const order = (revised: boolean) => ({
      name: 'order.csv', mimeType: 'text/csv', buffer: Buffer.from('filename,quantity\n' +
        [...designs].reverse().map((d) => `${d.name},${d.quantity + (revised ? d.added : 0)}`).join('\n')),
    });
    const drop = page.locator('.drop input[type=file]');
    const folder = info.outputPath('Drawings');
    mkdirSync(folder, { recursive: true });
    for (const { name, w } of designs) writeFileSync(join(folder, name), plate([[0, 0], [w, 0], [w, 15], [0, 15]]));
    await drop.setInputFiles(order(false));
    await openDxfFolder(page, folder);
    await page.getByRole('button', { name: 'Open 20 DXFs' }).click();
    for (const revised of [false, true]) {
      if (revised) {
        const project = await save(page, 'Project ZIP');
        await page.getByRole('button', { name: 'New', exact: true }).click();
        await page.locator('input[accept=".zip"]').setInputFiles(project.path);
        await expect(page.locator('.order-start')).toContainText('50 ordered');
        for (const check of await page.locator('input[aria-label$="is already cut"]').all()) await check.check();
        await expect(page.locator('.order-start')).toContainText('50 cut · 0 to cut');
        await drop.setInputFiles(order(true));
      }
      await expect(page.getByRole('dialog')).toContainText(revised ? '55 ordered · 5 to cut' : '50 ordered · 50 to cut');
      await page.getByRole('button', { name: 'Apply order' }).click();
      await page.getByLabel('Time').fill('4');
      await nest(page);
      const zip = await save(page, revised ? 'Download sheets not cut yet (ZIP)' : 'Download all sheets (ZIP)');
      expect(zipEntry(zip.path, 'order-check.csv').trim().split('\n')).toHaveLength(21);
      const list = zipEntry(zip.path, 'cutting-list.csv');
      for (const d of designs) expect(list.includes(`,${d.name},`)).toBe(!revised || d.added > 0);
      // Count every exported outline by its longest edge, independently of the layout JSON.
      const widths = zipNames(zip.path).filter((name) => name.endsWith('.dxf'))
        .flatMap((name) => cutBoxes(zipEntry(zip.path, name))).map(([x, y, x1, y1]) => Math.round(Math.max(x1 - x, y1 - y)));
      expect(widths.sort()).toEqual(designs.flatMap((d) => new Array(revised ? d.added : d.quantity).fill(d.w)).sort());
    }
  });

  test('drawings with one part each nest, every download works, and a saved project outlives the page', async ({ page }) => {
    await start(page);
    await page.locator('.drop input[type=file]').setInputFiles([
      { name: 'bracket.dxf', mimeType: 'image/vnd.dxf', buffer: plate([[0, 0], [80, 0], [80, 20], [20, 20], [20, 60], [0, 60]]) },
      { name: 'lid.dxf', mimeType: 'image/vnd.dxf', buffer: plate([[0, 0], [60, 0], [60, 40], [0, 40]]) },
      { name: 'foot.svg', mimeType: 'image/svg+xml', buffer: Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="30mm" height="30mm" viewBox="0 0 30 30"><circle cx="15" cy="15" r="14"/></svg>') },
    ]);
    await expect(page.locator('table.parts tbody tr')).toHaveCount(3);
    await page.getByLabel(/^Quantity of bracket/).fill('4');
    await page.getByLabel('Time').fill('3');
    await nest(page);
    await expect(page.locator('.summary')).toContainText('6/6');

    expect(readFileSync((await save(page, 'SVG')).path, 'utf8')).toContain('<g id="CUT"');
    expect(readFileSync((await save(page, 'DXF')).path, 'utf8')).toContain('\nCUT\n');
    expect(readFileSync((await save(page, 'Offcut DXF')).path, 'utf8')).toContain('\nSHEET\n');
    expect(zipEntry((await save(page, 'Download all sheets (ZIP)')).path, /^sheets\/.*\.dxf$/)).toContain('\nCUT\n');
    await page.getByText('Cut summary & quote').click();
    expect(readFileSync((await save(page, 'Download quote CSV')).path, 'utf8')).toContain('sheet-0,');

    await page.getByLabel('Project name').fill('Workshop');
    const project = await save(page, 'Project ZIP');
    expect(project.name).toBe('Workshop.zip');
    await page.getByRole('button', { name: 'Save', exact: true }).click();
    await expect(page.getByLabel('Open saved project').locator('option', { hasText: 'Workshop' })).toHaveCount(1);
    await page.reload();
    await page.getByLabel('Open saved project').selectOption('Workshop');
    await expect(page.locator('.summary')).toContainText('6/6');
    await page.getByRole('button', { name: 'New', exact: true }).click();
    await page.locator('header input[type=file]').setInputFiles(project.path);
    await expect(page.locator('.summary')).toContainText('6/6');
  });

  test('a LightBurn project nests and comes back as one', async ({ page }) => {
    await start(page);
    await page.locator('.drop input[type=file]').setInputFiles(repository('web/public/examples/desk-kit.lbrn2'));
    await expect(page.locator('table.parts tbody tr').first()).toBeVisible();
    await page.getByLabel('Time').fill('3');
    await nest(page);
    const saved = await save(page, 'LightBurn');
    expect(saved.name).toMatch(/\.lbrn2$/);
    expect(readFileSync(saved.path, 'utf8')).toContain('<LightBurnProject');
  });

  const examples: { title: string; file: string }[] = JSON.parse(readFileSync(repository('web/public/examples/examples.json'), 'utf8'));
  for (const example of examples) {
    test(`the example "${example.title}" is in the file, shows a layout as it searches and nests every part`, async ({ page }) => {
      await start(page);
      await page.getByRole('button', { name: `Try an example: ${example.title}` }).click();
      // The live view comes from the workers' progress; Stop is offered once every part has a place.
      await page.getByRole('button', { name: 'Stop and use this layout' }).click({ timeout: 90_000 });
      await expect(page.locator('.summary')).toContainText(/(\d+)\/\1(?!\d)/);
      await expect(page.locator('.summary')).toContainText('valid');
    });
  }
});

test('it names its version, carries the licences, and its links lead to full addresses beside the app', async ({ page }) => {
  await start(page);
  const [, version] = /^version = "([^"]+)"/m.exec(readFileSync(repository('Cargo.toml'), 'utf8'))!;
  await expect(page.locator('.offline')).toContainText(`Nestbolt ${version}`);
  await expect(page.locator('.offline')).toContainText('LightBurn projects is a preview feature');
  await expect(page.getByRole('link', { name: 'Download offline app (HTML)' })).toHaveCount(0);
  // The line is the window's last, and the app keeps the rest of it.
  await expect(page.locator('.offline a').first()).toBeInViewport();
  expect(await page.evaluate(() => document.documentElement.scrollHeight - innerHeight)).toBeLessThanOrEqual(0);

  const dialog = page.getByRole('dialog');
  await expect(dialog).toBeHidden();
  await page.getByRole('link', { name: 'third-party notices' }).click();
  await expect(dialog).toBeVisible();
  for (const text of ['Project ZIP', 'Find part', 'Retry check', 'Show sheet positions', '## preact', 'jagua-rs', 'FreeSewing', 'Permission is hereby granted']) {
    await expect(dialog).toContainText(text);
  }
  await dialog.getByRole('button', { name: 'Close' }).click();
  await expect(dialog).toBeHidden();

  const links = await page.locator('a[href]').evaluateAll((all) => all.map((a) => [a.getAttribute('href')!, a.getAttribute('target')]));
  expect(links.length).toBeGreaterThan(4);
  for (const [href, target] of links) {
    if (href !== '#about') expect([href, target], href!).toEqual([expect.stringMatching(/^https:\/\//), '_blank']);
  }
  await expect(page.getByRole('link', { name: 'Benchmark results' })).toHaveAttribute('href', 'https://skulitom.github.io/Nestbolt/results/');
});

test('in the Windows program it says where a download went, and speaks of a window', async ({ page }) => {
  await page.addInitScript(() => {
    const asked: string[] = [];
    Object.assign(window, { asked, ipc: { postMessage: (text: string) => asked.push(text) } });
  });
  await start(page);
  await expect(page.locator('.offline')).toContainText('in a window that needs no network');
  await expect(page.locator('.privacy')).toContainText('Everything runs in this program');
  await page.getByLabel('Project name').fill('Try this browser');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  // On a busy disk Firefox has taken more than 8 s to store a project. "every download works, and a saved project outlives the
  // page" keeps the usual 5 s, so that a save that became slow still fails.
  await expect(page.getByLabel('Open saved project').locator('option').last()).toHaveText('Try this browser', { timeout: 20_000 });
  const note = page.locator('.offline .saved');
  await expect(note).toBeHidden();
  const tell = (path: string | null) => page.evaluate((detail) => dispatchEvent(new CustomEvent('nestbolt-saved', { detail })), path);
  await tell('C:\\Users\\Zoë\\Downloads\\sheets (1).zip');
  await expect(note).toContainText('Saved as C:\\Users\\Zoë\\Downloads\\sheets (1).zip');
  await note.getByRole('button', { name: 'Show in folder' }).click();
  expect(await page.evaluate(() => (window as unknown as { asked: string[] }).asked)).toEqual(['show saved file']);
  await tell(null);
  await expect(note).toContainText('could not be saved');
  await note.getByRole('button', { name: 'Close this note' }).click();
  await expect(note).toBeHidden();
});

test("the Windows program's own test of itself passes on the page", async ({ page }) => {
  await page.addInitScript(() => {
    Object.assign(window, { ipc: { postMessage: (text: string) => { (window as unknown as { told: string }).told = text; } } });
  });
  await page.addInitScript({ path: repository('desktop/src/self_test.js') });
  page.on('download', (download) => page.evaluate((detail) => dispatchEvent(new CustomEvent('nestbolt-saved', { detail })), download.suggestedFilename()));
  await page.goto(file.href);
  await expect.poll(() => page.evaluate(() => (window as unknown as { told?: string }).told), { timeout: 150_000 }).toMatch(/^self-test placed and checked: self-test\.svg 2\/2, /);
});

test('a renamed copy finds the saved projects in Chromium and starts empty in Firefox, as the privacy page says', async ({ page, browserName }, info) => {
  const copy = info.outputPath('Nestbolt, 100% #2.html');
  copyFileSync(file, copy);
  await start(page);
  await page.getByLabel('Project name').fill('Workshop');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  const saved = page.getByLabel('Open saved project').locator('option', { hasText: 'Workshop' });
  await expect(saved).toHaveCount(1, { timeout: 20_000 });
  await start(page, pathToFileURL(copy).href);
  await page.getByRole('button', { name: 'Try an example: interlocking gears' }).waitFor();
  await expect(saved).toHaveCount(browserName === 'firefox' ? 0 : 1);
  await start(page);
  await expect(saved).toHaveCount(1);
});

test('it cannot use the network, even where there is one', async ({ page, requests }) => {
  await start(page);
  const outcome = await page.evaluate(async () => {
    const refused: string[] = [];
    document.addEventListener('securitypolicyviolation', (event) => refused.push(event.effectiveDirective));
    const attempt = await fetch('https://skulitom.github.io/Nestbolt/').then(() => 'sent', () => 'refused');
    // Even a data URL is unnecessary now that workers receive the checked bytes.
    const data = await fetch('data:application/wasm;base64,AGFzbQEAAAA=').then(() => 'read', () => 'refused');
    const picture = new Image();
    const loaded = new Promise((resolve) => { picture.onload = () => resolve('loaded'); picture.onerror = () => resolve('refused'); });
    picture.src = 'https://skulitom.github.io/Nestbolt/og/app.png';
    return { attempt, data, picture: await loaded, refused: refused.sort() };
  });
  expect(outcome).toEqual({ attempt: 'refused', data: 'refused', picture: 'refused', refused: ['connect-src', 'connect-src', 'img-src'] });
  // Chromium can name refused attempts as requests. No other test may ask for any.
  requests.length = 0;
});

test('the file shows Chinese when its address asks for it, and nests', async ({ page }) => {
  await start(page);
  const licences = await page.locator('dialog pre').textContent();
  await start(page, `${file.href}?lang=zh`);
  await expect(page.locator('.translation-note')).toBeVisible();
  expect(await page.locator('dialog pre').textContent() === licences, 'the licences are not translated').toBe(true);
  await page.locator('.drop input[type=file]').setInputFiles(repository('examples/parts.svg'));
  await page.getByLabel('时间').fill('2');
  await page.getByRole('button', { name: '排样', exact: true }).click();
  await expect(page.locator('.summary')).toContainText('有效', { timeout: 90_000 });
});

test('an incomplete copy says so', async ({ page }, info) => {
  const whole = readFileSync(file);
  for (const share of [0.5, 0.999]) {
    const part = info.outputPath(`${share}.html`);
    writeFileSync(part, whole.subarray(0, Math.floor(whole.length * share)));
    await page.goto(pathToFileURL(part).href);
    await expect(page.locator('#app')).toContainText('this copy of the file is incomplete');
  }
});

for (const [what, breakIt] of [
  ['has no WebAssembly', () => { delete (window as { WebAssembly?: unknown }).WebAssembly; }],
  ['cannot read the engine', () => { WebAssembly.validate = () => false; }],
] as const) {
  test(`a browser that ${what} gets a sentence instead of an app that does not work`, async ({ page }) => {
    await page.addInitScript(breakIt);
    await page.goto(file.href);
    await expect(page.locator('#app')).toHaveText(/^Nestbolt cannot start: this browser is too old .* in Chrome or Edge \d+ or later, or in Firefox \d+ or later\.$/);
  });
}
