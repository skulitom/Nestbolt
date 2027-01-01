import { expect, test, type Page } from '@playwright/test';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { cutBoxes } from './count.js';
import { nest } from './nest.js';
import { checkDxfFolder, openDxfFolder } from './open-folder.js';
import { writeWorkshopDxf } from './usb-job.js';
import { zipEntry, zipNames } from './zip-entry.js';
import { makeZip } from './make-zip.js';

const kit = new URL('../../target/workshop/', import.meta.url);
const path = (name: string) => fileURLToPath(new URL(name, kit));
const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true }).first();

test.use({ offline: true, launchOptions: { firefoxUserPrefs: { 'security.fileuri.strict_origin_policy': true } } });

async function start(page: Page) {
  const context = page.context();
  const unexpected: string[] = [];
  context.on('request', r => {
    // Watching both tabs also picks up Edge's built-in Downloads panel on Windows.
    if (/^edge:\/\/(downloads-hub|fileicon|resources)\//.test(r.url())) return;
    if (!/^(file|data|blob):/.test(r.url())) unexpected.push(r.url());
  });
  await page.goto(new URL('START-HERE.html', kit).href);
  const [app] = await Promise.all([
    context.waitForEvent('page'), page.getByRole('link', { name: 'Start and open Nestbolt' }).click(),
  ]);
  await expect(app.locator('.app header h1')).toHaveText('Nestbolt');
  await expect(app).toHaveTitle(/Workshop preview/);
  await expect(button(page, 'Check cutting ZIP')).toBeVisible();
  return { app, unexpected };
}

async function save(page: Page, name: string) {
  const [download] = await Promise.all([page.waitForEvent('download'), button(page, name).click()]);
  return download;
}

async function check(page: Page, file: string) {
  const [choose] = await Promise.all([page.waitForEvent('filechooser'), button(page, 'Check cutting ZIP').click()]);
  await choose.setFiles(file);
}

test('the offline app replays an exact-width panel and preserves both clearances in the DXF', async ({ page }, info) => {
  const panel = info.outputPath('panel.dxf'), foot = info.outputPath('foot.dxf');
  writeWorkshopDxf(panel, [[0, 0], [1479.99, 0], [1479.99, 1720], [0, 1720]]);
  writeWorkshopDxf(foot, [[0, 0], [100, 0], [100, 120], [0, 120]]);
  const { app, unexpected } = await start(page);
  await app.locator('.drop input[type=file]').setInputFiles([panel, foot]);
  await expect(app.locator('table.parts input[aria-label^="Quantity of "]')).toHaveCount(2);
  const sheet = app.locator('.sheet-row').first();
  await sheet.getByLabel('Width').fill('1500');
  await sheet.getByLabel('Height').fill('3000');
  await sheet.getByLabel('Margin').fill('10');
  await app.getByLabel('Part spacing').fill('4');
  await app.getByLabel('Edge spacing').fill('0');
  await app.getByLabel('Time').fill('1');
  await app.getByText('Advanced', { exact: true }).click();
  await app.getByLabel('Workers').fill('1');
  await expect(app.getByLabel('Quick initial layout', { exact: true })).not.toBeChecked();
  await app.getByLabel('Repeatable', { exact: true }).check();
  await app.getByLabel('Wait up to').fill('60');

  const run = async () => {
    await nest(app);
    const file = await (await save(app, 'Project ZIP')).path();
    expect(JSON.parse(zipEntry(file, 'project.json')).result).toMatchObject({ seconds: 1, repeatable: true });
    return readFileSync(await (await save(app, 'DXF')).path(), 'utf8');
  };
  const first = await run();
  const boxes = cutBoxes(first).sort((a, b) => (b[2] - b[0]) - (a[2] - a[0]));
  expect(boxes).toHaveLength(2);
  const [wide, small] = boxes;
  // DXF import adds 0.005 mm at each edge and 0.01 mm between parts.
  expect(wide[0]).toBeCloseTo(10.005, 6);
  expect(wide[2]).toBeCloseTo(1489.995, 6);
  expect(Math.max(small[1] - wide[3], wide[1] - small[3])).toBeGreaterThanOrEqual(4.01 - 1e-7);
  expect(await run()).toBe(first);
  expect(unexpected).toEqual([]);
});

test('taking the first quick layout keeps all 250 cuts from a folder of 100 DXFs', async ({ page }, info) => {
  const dir = info.outputPath('Strips');
  mkdirSync(dir, { recursive: true });
  const designs = Array.from({ length: 100 }, (_, i) => ({
    name: `Strip #${i + 1}.dxf`, width: i + 14, quantity: 1 + i % 4,
  }));
  for (const { name, width } of designs) {
    writeWorkshopDxf(join(dir, name), [[0, 0], [width, 0], [width, 8], [0, 8]]);
  }
  const rows = designs.map(d => `${d.name}\t${d.quantity}`).reverse();
  writeFileSync(join(dir, 'Order.tsv'), ['filename\tquantity', ...rows, ''].join('\r\n'));

  const { app, unexpected } = await start(page);
  await openDxfFolder(app, dir);
  await app.getByRole('checkbox', { name: 'Review quantities from Order.tsv' }).check();
  await button(app, 'Open 100 DXFs').click();
  await expect(app.getByRole('dialog')).toContainText('250 ordered · 250 to cut', { timeout: 60_000 });
  await button(app, 'Apply order').click();
  await app.getByText('Advanced', { exact: true }).click();
  await app.getByLabel('Quick initial layout', { exact: true }).check();
  await button(app, 'Nest').click();
  await button(app, 'Stop and use this layout').click({ timeout: 60_000 });
  await expect(app.locator('.summary')).toContainText('250/250', { timeout: 30_000 });
  await expect(app.locator('.order-status')).toContainText('Order matches');

  // Find the shortest strip and leave the view enlarged during export.
  await button(app, 'Find part').click();
  const search = app.getByRole('dialog').getByRole('searchbox');
  await search.fill('Strip #1.dxf #1');
  await search.press('Enter');
  const strip = button(app, 'Strip #1-1 #1');
  await expect(strip).toBeFocused();
  const size = (await strip.boundingBox())!;
  await button(app, 'Zoom to part').click();
  await expect(button(app, 'Fit sheet')).toBeVisible();
  await expect(strip).toBeInViewport();
  expect((await strip.boundingBox())!.width).toBeGreaterThan(2 * size.width);

  // Match each exported outline to its design even if the search rotated it.
  const file = await (await save(app, 'Download all sheets (ZIP)')).path();
  const widths = zipNames(file).filter(name => name.endsWith('.dxf'))
    .flatMap(name => cutBoxes(zipEntry(file, name))).map(([x, y, x1, y1]) => Math.round(Math.max(x1 - x, y1 - y)));
  expect(widths.sort()).toEqual(designs.flatMap(d => Array(d.quantity).fill(d.width)).sort());
  expect(unexpected).toEqual([]);
});

test('the offline trial checks real cutting ZIPs after saving, reopening and revising the order', async ({ page }, info) => {
  const { app, unexpected } = await start(page);
  await openDxfFolder(app, path('Job'));
  const order = app.getByRole('checkbox', { name: 'Review quantities from order.csv' });
  await expect(order).not.toBeChecked();
  await order.check();
  await button(app, 'Open 20 DXFs').click();
  await expect(app.locator('table.parts tbody tr')).toHaveCount(20, { timeout: 30_000 });
  await expect(app.getByRole('dialog')).toContainText('50 ordered · 50 to cut');
  await button(app, 'Apply order').click();
  await app.getByLabel('Project name').fill('Trial');
  // Exercise the same search budget the operator gets on a fresh machine.
  await nest(app);
  const first = await (await save(app, 'Download all sheets (ZIP)')).path();
  await check(page, first);
  await expect(page.getByText('First order matches')).toBeVisible();
  await expect(page.getByText(/^50 pieces on/)).toBeVisible();
  await button(page, 'Continue to revision').click();
  await button(page, 'Start revision').click();

  const project = await (await save(app, 'Project ZIP')).path();
  await button(app, 'New').click();
  await app.locator('input[accept=".zip"]').setInputFiles(project);
  await expect(app.locator('.order-start')).toContainText('50 ordered');
  const picker = app.getByRole('dialog').getByLabel('Sheets ZIP', { exact: true });
  const matches = app.getByRole('dialog').getByRole('status');
  await button(app, 'Check sheet files').click();
  await picker.setInputFiles(first);
  await expect(matches).toContainText('files match the current export', { timeout: 20_000 });
  await button(app, 'Done').click();
  for (const mark of await app.locator('input[aria-label$="is already cut"]').all()) await mark.check();
  await expect(app.locator('.order-start')).toContainText('50 cut · 0 to cut');
  await button(app, 'Revise order').click();
  await app.getByRole('dialog').getByLabel('Order file').setInputFiles(path('Revision/revised-order.csv'));
  await expect(app.getByRole('dialog')).toContainText('55 ordered · 5 to cut');
  await button(app, 'Apply order').click();
  await nest(app);
  const next = await (await save(app, 'Download sheets not cut yet (ZIP)')).path();
  await button(app, 'Check sheet files').click();
  await picker.setInputFiles(first);
  const mismatch = app.getByRole('dialog').getByRole('alert');
  await expect(mismatch).toContainText('Extra in this ZIP', { timeout: 20_000 });
  await expect(mismatch).toContainText('Trial-sheet-0.dxf');
  await picker.setInputFiles(next);
  await expect(matches).toContainText('files match the current export', { timeout: 20_000 });
  const folder = info.outputPath('Cutting');
  mkdirSync(folder);
  for (const name of zipNames(next).filter(n => n.endsWith('.dxf'))) {
    writeFileSync(join(folder, name.slice('sheets/'.length)), zipEntry(next, name));
  }
  await checkDxfFolder(app, folder);
  await expect(matches).toContainText(/DXFs? match/, { timeout: 20_000 });
  writeFileSync(join(folder, 'Trial-sheet-0.dxf'), zipEntry(first, 'sheets/Trial-sheet-0.dxf'));
  await checkDxfFolder(app, folder);
  await expect(mismatch).toContainText('Extra in this folder', { timeout: 20_000 });
  await expect(mismatch).toContainText('Trial-sheet-0.dxf');
  await button(app, 'Done').click();
  await check(page, next);
  await expect(page.getByText('Additions match')).toBeVisible();
  await expect(page.getByText(/^5 pieces on/)).toBeVisible();
  await button(page, 'Record observations').click();
  await expect(button(page, 'Save trial report')).toBeDisabled();
  await page.getByLabel('Who ran the trial?').selectOption('automated');
  await page.getByLabel('Was help needed').selectOption('alone');
  await page.getByText('Compare counts by design').click();
  await expect(page.locator('tbody tr')).toHaveCount(20);
  await expect(page.locator('td.wrong')).toHaveCount(0);
  const report = await save(page, 'Save trial report');
  expect(report.suggestedFilename()).toBe('Nestbolt-trial-result.json');
  const result = JSON.parse(readFileSync(await report.path(), 'utf8'));
  expect(result.runId).toMatch(/^[a-f0-9]{32}$/);
  expect(result).toMatchObject({
    format: 'nestbolt-workshop-1', session: 'automated', decision: 'Unscored',
    tasks: {
      first: { checks: 1, outcome: { differences: 0, pieces: 50, linked: true } },
      revision: { checks: 1, outcome: { differences: 0, pieces: 5, linked: true } },
    },
  });
  expect(result.tasks.first.elapsedMs).toBeGreaterThan(0);
  expect(result.tasks.revision.elapsedMs).toBeGreaterThan(0);
  await page.goto(new URL('../../target/workshop-review/REVIEW-REPORTS.html', import.meta.url).href);
  await page.locator('input[type=file]').setInputFiles(await report.path());
  await expect(page.getByRole('status')).toHaveText('1 included · 0 duplicates · 0 conflicting saves · 0 rejected');
  await expect(page.locator('.rehearsals')).toContainText('1 automated');
  await expect(page.locator('.scores')).toHaveCount(0);
  await page.locator('summary').click();
  await expect(page.locator('.tasks')).toContainText('50 pieces');
  await expect(page.locator('.tasks')).toContainText('5 pieces');
  expect(unexpected).toEqual([]);
});

test('a corrected order keeps the first ZIP with just one copy of each drawing', async ({ page }) => {
  const { app, unexpected } = await start(page);
  await openDxfFolder(app, path('Job'));
  await expect(app.getByRole('dialog')).toContainText('Drawings only');
  await button(app, 'Open 20 DXFs').click();
  await expect(app.locator('table.parts tbody tr')).toHaveCount(20, { timeout: 30_000 });
  await app.getByLabel('Time').fill('3');
  await nest(app);
  await check(page, await (await save(app, 'Download all sheets (ZIP)')).path());
  await expect(page.getByRole('alert')).toContainText('One copy of each design · 16 designs differ');

  await button(app, 'Import order').click();
  await app.getByRole('dialog').getByLabel('Order file').setInputFiles(path('Job/order.csv'));
  await expect(app.getByRole('dialog')).toContainText('50 ordered');
  await button(app, 'Apply order').click();
  await nest(app);
  await check(page, await (await save(app, 'Download all sheets (ZIP)')).path());
  await expect(page.getByText('First order matches')).toBeVisible();
  await button(page, 'Finish without revision').click();
  await expect(page.locator('.summary')).toContainText('One copy of each design');
  await page.getByLabel('Who ran the trial?').selectOption('automated');
  await page.getByLabel('Was help needed').selectOption('alone');
  const saved = await save(page, 'Save trial report');
  expect(JSON.parse(readFileSync(await saved.path(), 'utf8')).tasks.first).toMatchObject({
    checks: 2, firstCheck: { outcome: { pieces: 20, differences: 16 } },
    outcome: { pieces: 50, differences: 0, linked: true },
  });
  expect(unexpected).toEqual([]);
});

test('a failed attempt can be recorded without saving filenames or file contents', async ({ page }) => {
  const { unexpected } = await start(page);
  await page.locator('input[type=file]').setInputFiles({
    name: 'private.zip', mimeType: 'application/zip',
    buffer: Buffer.from(await makeZip([{ name: 'project.json', data: 'Confidential contents' }])),
  });
  await expect(page.getByRole('alert')).toContainText('editable project');
  await button(page, 'I couldn’t finish').click();
  await button(page, 'Keep going').click();
  await page.locator('input[type=file]').setInputFiles({
    name: 'private.zip', mimeType: 'application/zip', buffer: Buffer.from('Confidential contents'),
  });
  await expect(page.getByRole('alert')).toBeVisible();
  await button(page, 'I couldn’t finish').click();
  await button(page, 'End attempt').click();
  await expect(page.locator('.summary')).toContainText('Editable project instead of cutting files');
  await page.getByLabel('Who ran the trial?').selectOption('automated');
  await page.getByLabel('Was help needed').selectOption('assisted');
  await page.getByLabel('Where did you first slow down').selectOption('Downloading the cutting ZIP');
  const result = readFileSync(await (await save(page, 'Save trial report')).path(), 'utf8');
  expect(result).not.toMatch(/private\.zip|Confidential contents/);
  const report = JSON.parse(result);
  expect(report).toMatchObject({ decision: 'Unscored', difficulty: 'Downloading the cutting ZIP' });
  expect(report.tasks.first).toMatchObject({
    checks: 2, problem: 'unverified file', firstCheck: { problem: 'unverified file', issue: 'project' },
  });
  await page.getByLabel('What slowed you down?').fill('Picked the wrong kind of ZIP');
  const amended = JSON.parse(readFileSync(await (await save(page, 'Save trial report')).path(), 'utf8'));
  expect(amended).toEqual({ ...report, notes: 'Picked the wrong kind of ZIP' });
  expect(unexpected).toEqual([]);
});
