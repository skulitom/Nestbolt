import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import type { Project } from '../src/types.js';
import { nest } from './nest.js';
import { zipEntry } from './zip-entry.js';

// One end-to-end test per v1 feature through the browser app (the CLI has the
// same set in crates/cli/tests/features.rs). examples/parts.svg imports as
// parts-1 frame (80 x 60, 60 x 40 window), parts-2 washer (24 mm), parts-3
// bracket and parts-4 elliptical tab.
const example = (name: string) => fileURLToPath(new URL(`../../examples/${name}`, import.meta.url));
const fixture = (name: string) => fileURLToPath(new URL(`./fixtures/${name}`, import.meta.url));

type Layout = { sheets: { id: string; stock_id: string }[];
  placements: { part_id: string; transform: { rotation_radians: number; mirrored: boolean } }[] };
type ProjectFile = { request: Project['request'];
  result: { layout: Layout; validation: { valid: boolean }; seconds: number; repeatable: boolean } };

async function project(page: Page): Promise<ProjectFile> {
  const [archive] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP' }).click()]);
  return JSON.parse(zipEntry(await archive.path(), 'project.json'));
}

/** Import files, keep only the given parts with quantities, one sheet size, one worker. */
async function setUp(page: Page, files: string[], keep: Record<string, number>, w: number, h: number, seconds = 5) {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(files);
  await expect(page.locator('table.parts tbody tr').first()).toBeVisible();
  const ids = await page.getByRole('button', { name: /^Remove / }).evaluateAll((buttons) =>
    buttons.map((b) => b.getAttribute('aria-label')!.replace('Remove ', '')));
  for (const id of ids.filter((id) => !(id in keep))) {
    await page.getByRole('button', { name: `Remove ${id}`, exact: true }).click();
  }
  for (const [id, quantity] of Object.entries(keep)) await page.getByLabel(`Quantity of ${id}`).fill(String(quantity));
  const sheet = page.locator('fieldset.sheet-row').first();
  await sheet.getByLabel('Width').fill(String(w));
  await sheet.getByLabel('Height').fill(String(h));
  await page.getByLabel('Time').fill(String(seconds));
  await page.getByText('Advanced').click();
  await page.getByLabel('Workers').fill('1');
  return sheet;
}

const metric = async (page: Page, name: string) =>
  Number(await page.locator('.summary div', { hasText: name }).locator('dd').innerText());

test('lead allowances expose flags, reserve offcuts and export a separate review layer', async ({ page }, testInfo) => {
  const source = fileURLToPath(new URL('../../crates/core/tests/fixtures/leads.svg', import.meta.url));
  // Exercise lead behavior with the usual five-second functional-test budget.
  // One second can expire before a complete layout exists on shared CI runners.
  const sheet = await setUp(page, [source], { 'leads-1': 2 }, 60, 35);
  await sheet.getByLabel('Margin').fill('0');
  await page.getByLabel('Lead-in allowances', { exact: true }).check();
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeDisabled();
  await page.getByLabel('Lead kerf').fill('0.2');
  await page.getByLabel('Lead length').fill('0.4');
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeDisabled();
  await page.getByLabel('Lead length').fill('3');
  await page.getByLabel('Outer lead angle').fill('45.001');
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeDisabled();
  await page.getByLabel('Outer lead angle').fill('45');
  await page.getByLabel('Lead style').selectOption('arc');
  await nest(page);
  await expect(page.locator('.lead-report')).toContainText('4/6 contours have checked space', { timeout: 90_000 });
  await expect(page.locator('.lead-report')).toContainText('2 need manual attention');
  await expect(page.locator('.lead-preview')).toHaveCount(4);
  expect(await page.locator('svg.sheet').first().evaluate(el => el.getBoundingClientRect().height)).toBeGreaterThan(150);
  // Wider fonts, as on Linux, wrap the row under the sheet; the drawing keeps its size.
  const wide = await page.addStyleTag({ content: 'figcaption * { font-size: 16px !important }' });
  expect(await page.locator('svg.sheet').first().evaluate(el => el.getBoundingClientRect().height)).toBeGreaterThan(150);
  await wide.evaluate((style) => (style as Element).remove());
  await expect(page.locator('[role=alert]')).toHaveCount(0);
  const [archive] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP' }).click()]);
  const saved = JSON.parse(zipEntry(await archive.path(), 'project.json'));
  expect(saved.request.lead_in.style).toBe('arc');
  expect(saved.result.validation.metrics.placed_area).toBeCloseTo(391.68, 5);
  expect(saved.result.lead_in.validation.valid).toBe(true);
  expect(saved.result.lead_in.validation.source_checked).toBe(true);
  expect(saved.result.lead_in.validation.coverage).toEqual({ expected_contours: 6, reserved_contours: 4, flagged_contours: 2 });
  expect(saved.result.lead_in.parts.flatMap((p: { reservations: { shortened: boolean }[] }) => p.reservations).filter((r: { shortened: boolean }) => r.shortened)).toHaveLength(2);
  await expect(page.locator('.lead-report')).toContainText('1.2 mm lead.');
  const svg = zipEntry(await archive.path(), `sheets/${saved.result.layout.sheets[0].id}.svg`);
  expect(svg).toContain('id="LEADIN"');expect(svg).toContain('stroke="#ff0000"');
  const dxf = zipEntry(await archive.path(), `sheets/${saved.result.layout.sheets[0].id}.dxf`);
  expect(dxf).toContain('LEADIN');
  await testInfo.attach('lead-project', { body: JSON.stringify(saved), contentType: 'application/json' });
  await testInfo.attach('lead-controls', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' });
  await page.locator('.results').evaluate(el => el.scrollTo(0, el.scrollHeight));
  await testInfo.attach('lead-preview', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' });
  await page.getByLabel('Common-line cutting', { exact: true }).check();
  await page.getByLabel('Kerf mm', { exact: true }).fill('0.3');
  await expect(page.getByLabel('Lead kerf')).toHaveValue('0.3');
  await page.getByLabel('Lead-in allowances', { exact: true }).uncheck();
  await expect(page.locator('.lead-report')).toHaveCount(0);
});

for (const bonus of [false, true]) {
test(`common-line kerf overrides spacing and exports its own compensated layer (bonus ${bonus})`, async ({ page }, testInfo) => {
  const source = fileURLToPath(new URL('../../crates/core/tests/fixtures/common-panels.svg', import.meta.url));
  const sheet = await setUp(page, [source], { 'common-panels-1': 2 }, 86, 36, 1);
  await sheet.getByLabel('Margin').fill('0');
  await page.getByLabel('Repeatable', { exact: true }).check();
  await page.getByLabel('Part spacing').fill('5');
  await page.getByLabel('Common-line cutting', { exact: true }).check();
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeDisabled();
  await expect(page.getByLabel('Search for more shared cuts')).not.toBeChecked();
  if (bonus) await page.getByLabel('Search for more shared cuts').check();
  await page.getByLabel('Kerf mm', { exact: true }).fill('0.2');
  await expect(page.getByLabel('Search for more shared cuts')).toBeChecked({ checked: bonus });
  await expect(page.getByLabel('Part spacing')).toBeDisabled();
  await expect(page.getByLabel('Part spacing')).toHaveValue('0.2');
  await nest(page);
  const saved = await project(page);
  expect(!!saved.request.common_line?.search_bonus).toBe(bonus);
  await testInfo.attach('common-line-project', { body: JSON.stringify(saved), contentType: 'application/json' });
  await expect(page.locator('.common-line-report')).toContainText('30.0 mm saved');
  const [archive] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Download all sheets (ZIP)' }).click()]);
  const svg = zipEntry(await archive.path(), `sheets/${saved.result.layout.sheets[0].id}.svg`);
  expect(svg).toContain('id="COMMON"');
  expect(svg).toContain('stroke="#0000ff"');
  await page.getByLabel('Common-line cutting', { exact: true }).uncheck();
  await expect(page.getByLabel('Part spacing')).toHaveValue('5');
  await expect(page.locator('.common-line-report')).toHaveCount(0);
});
}

test('drawn tool paths cut the shared edge once and survive reopening', async ({ page }) => {
  const source = fileURLToPath(new URL('../../crates/core/tests/fixtures/common-panels.svg', import.meta.url));
  const sheet = await setUp(page, [source], { 'common-panels-1': 2 }, 86, 36, 1);
  await sheet.getByLabel('Margin').fill('0');
  await page.getByLabel('Repeatable', { exact: true }).check();
  await page.getByLabel('Part spacing').fill('5');
  await page.getByLabel('Common-line cutting').check();
  const paths = page.getByLabel('Drawn lines are tool paths');
  const leads = page.getByLabel('Lead-in allowances', { exact: true });
  await expect(paths).not.toBeChecked();
  await leads.check();
  await expect(paths).toBeDisabled();
  await leads.uncheck();
  await page.getByLabel('Kerf mm', { exact: true }).fill('0.2');
  await page.getByLabel('Search for more shared cuts').check();
  await paths.check();
  await expect(leads).toBeDisabled();
  await expect(page.getByLabel('Part spacing')).toHaveValue('0');
  await expect(page.getByLabel('Kerf mm', { exact: true })).toHaveCount(0);
  await nest(page);
  await expect(page.locator('.common-line-report')).toContainText('30.0 mm saved');
  const [archive] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP' }).click()]);
  const path = await archive.path();
  const saved: ProjectFile = JSON.parse(zipEntry(path, 'project.json'));
  expect(saved.request.common_line).toEqual({ tool_paths: true, search_bonus: true });
  const svg = zipEntry(path, `sheets/${saved.result.layout.sheets[0].id}.svg`);
  const cuts = svg.split('<g id="CUT"')[1].split('</g>')[0];
  expect(cuts.match(/<path /g)).toHaveLength(2);
  expect(cuts).not.toContain('Z');
  expect(svg.split('<g id="COMMON"')[1].split('</g>')[0].match(/<path /g)).toHaveLength(1);
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await page.locator('input[type=file][accept=".zip"]').setInputFiles(path);
  await expect(paths).toBeChecked();
  await expect(page.getByLabel('Part spacing')).toHaveValue('0');
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeEnabled();
  await paths.uncheck();
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeDisabled();
  await expect(leads).toBeEnabled();
  await page.getByLabel('Common-line cutting').uncheck();
  await expect(page.getByLabel('Part spacing')).toHaveValue('5');
});

test('a longer wait keeps the work budget and a timed-out replay stays usable with a warning', async ({ page }) => {
  await setUp(page, [example('parts.svg')], { 'parts-3': 2 }, 300, 150, 1);
  const repeat = page.getByLabel('Repeatable', { exact: true });
  const limit = page.getByLabel('Wait up to');
  await expect(limit).toHaveCount(0);
  await repeat.check();
  await expect(limit).toHaveAttribute('placeholder', '1');
  await limit.fill('3601');
  await limit.blur();
  await expect(limit).toHaveValue('3600');
  await limit.fill('2');
  await page.getByLabel('Time').fill('3');
  await expect(limit).toHaveValue('3');
  await limit.clear();
  await expect(limit).toHaveAttribute('placeholder', '3');
  await page.getByLabel('Time').fill('1');
  await limit.fill('60');
  await nest(page);
  const first = await project(page);
  expect(first.result.repeatable).toBe(true);
  expect(first.result.seconds).toBe(1);

  // The same search cannot reproduce a hand edit.
  await page.getByRole('button', { name: 'parts-3 #1', exact: true }).focus();
  await page.keyboard.press('ArrowUp');
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeEnabled();
  const edited = await project(page);
  expect(edited.result.layout).not.toEqual(first.result.layout);
  expect(edited.result.repeatable).toBe(false);

  // Simulate only a missed deadline, independent of how fast this machine is.
  // The second layout, its checks and both ZIP exports come from the real engine.
  await page.evaluate(() => {
    window.Worker = class extends Worker {
      constructor(...args: ConstructorParameters<typeof Worker>) {
        super(...args);
        this.addEventListener('message', ({ data }) => {
          if (data.type === 'done' && typeof data.value === 'string' && data.value.includes('"repeatable"')) {
            data.value = JSON.stringify({ ...JSON.parse(data.value), repeatable: false });
          }
        });
      }
    };
  });
  await nest(page);
  await expect(page.locator('.edit-bar [role="status"]')).toContainText('Another run may differ');
  const stopped = await project(page);
  expect(stopped.result.repeatable).toBe(false);
  expect(stopped.result.layout).toEqual(first.result.layout);
  await repeat.uncheck();
  await expect(limit).toHaveCount(0);
});

test('quick initial layout is optional and survives project export and reopening', async ({ page }) => {
  await setUp(page, [example('parts.svg')], { 'parts-3': 8 }, 300, 150, 1);
  const quick = page.getByLabel('Quick initial layout', { exact: true });
  await expect(quick).not.toBeChecked();
  await quick.check();
  await page.getByLabel('Repeatable', { exact: true }).check();
  await nest(page);
  await expect(page.locator('.summary')).toContainText('8/8');
  const saved = await project(page);
  expect(saved.request.quick_start).toBe(true);
  expect(saved.result.validation.valid).toBe(true);
  const [archive] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP', exact: true }).click()]);
  const path = await archive.path();
  expect(zipEntry(path, `sheets/${saved.result.layout.sheets[0].id}.svg`)).toContain('<svg');
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await page.locator('input[type=file][accept=".zip"]').setInputFiles(path);
  await expect(quick).toBeChecked();
  await expect(page.locator('.summary')).toContainText('8/8');
  await quick.uncheck();
  expect((await project(page)).request.quick_start).toBeUndefined();
});

test('background archives keep individual cutting files and release their workers', async ({ page }) => {
  await setUp(page, [example('parts.svg')], { 'parts-3': 8 }, 300, 150, 1);
  await page.getByLabel('Quick initial layout', { exact: true }).check();
  await nest(page);
  const saved = await project(page);
  const sheet = saved.result.layout.sheets[0].id;
  const baseline: Record<string, string> = {};
  for (const format of ['SVG', 'DXF']) {
    const [file] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: format, exact: true }).first().click()]);
    baseline[format.toLowerCase()] = readFileSync(await file.path(), 'utf8');
  }
  for (const name of ['Project ZIP', 'Download all sheets (ZIP)']) {
    const [file] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name, exact: true }).click()]);
    const path = await file.path();
    for (const format of ['svg', 'dxf']) expect(zipEntry(path, `sheets/${sheet}.${format}`)).toBe(baseline[format]);
    if (name === 'Project ZIP') expect(JSON.parse(zipEntry(path, 'project.json')).result.validation.valid).toBe(true);
    else expect(() => zipEntry(path, 'project.json')).toThrow();
    // Only the existing import/individual-export utility remains alive.
    await expect.poll(() => page.workers().length).toBe(1);
  }
});

test('a rejected archive reports the validation error and releases its worker', async ({ page }) => {
  await setUp(page, [example('parts.svg')], { 'parts-3': 1 }, 300, 150, 1);
  await page.getByLabel('Quick initial layout', { exact: true }).check();
  await nest(page);
  // Reopening now checks a saved layout before it can reach the archive worker.
  // Change only the worker's copy so we still exercise its independent check.
  await page.evaluate(() => {
    const send = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (message) {
      if (!message.includeProject) return send.call(this, message);
      Worker.prototype.postMessage = send;
      const copy = structuredClone(message);
      copy.project.result.layout.placements[0].transform.translation = [-1000, -1000];
      send.call(this, copy);
    };
  });
  let downloads = 0;
  page.on('download', () => downloads++);
  await page.getByRole('button', { name: 'Project ZIP', exact: true }).click();
  const failed = page.getByRole('dialog', { name: 'ZIP download failed' });
  await expect(failed.getByRole('alert')).toContainText('layout failed independent validation');
  await expect(failed.getByRole('progressbar')).toHaveCount(0);
  await expect.poll(() => page.workers().length).toBe(1);
  expect(downloads).toBe(0);
  await failed.getByRole('button', { name: 'Back to job' }).click();
  await expect(failed).toHaveCount(0);
  expect((await project(page)).result.validation.valid).toBe(true);
  await expect.poll(() => page.workers().length).toBe(1);
  expect(downloads).toBe(1);
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('DXF and SVG import; exports keep arcs and curves', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles([example('fidelity/plate-in.dxf'), example('fidelity/curves-mm.svg')]);
  await expect(page.locator('table.parts tbody tr td[title*="plate-in.dxf"]').first()).toBeVisible();
  await expect(page.locator('table.parts tbody tr td[title*="curves-mm.svg"]').first()).toBeVisible();
  const sheet = page.locator('fieldset.sheet-row').first();
  await sheet.getByLabel('Width').fill('400');
  await sheet.getByLabel('Height').fill('300');
  await page.getByLabel('Time').fill('5');
  await page.getByText('Advanced').click();
  await page.getByLabel('Workers').fill('1');
  // Test import/export fidelity from a complete initial layout. A five-second
  // stochastic search can expire before placing all curves on shared runners.
  await page.getByLabel('Quick initial layout', { exact: true }).check();
  await nest(page);
  const saved = await project(page);
  expect(saved.request.quick_start).toBe(true);
  expect(saved.result.layout.placements).toHaveLength(8);
  const [svg] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'SVG', exact: true }).first().click()]);
  expect(readFileSync(await svg.path(), 'utf8')).toMatch(/ [AC] /);
  const [dxf] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'DXF', exact: true }).first().click()]);
  expect(readFileSync(await dxf.path(), 'utf8')).toMatch(/\n(ARC|ELLIPSE)\r?\n/);
});

test('fewest sheets with margins; the last sheet keeps one offcut', async ({ page }) => {
  // 16 washers fit a 100 mm square, so 20 need two sheets.
  const sheet = await setUp(page, [example('parts.svg')], { 'parts-2': 20 }, 105, 105);
  await sheet.getByLabel('Margin').fill('2.5');
  await page.getByLabel('Edge spacing').fill('0');
  await nest(page);
  expect(await metric(page, 'Sheets')).toBe(2);
  expect(await metric(page, 'Material')).toBeLessThan(1.5);
  await expect(page.locator('.summary')).toContainText('20/20');
  await expect(page.locator('svg.sheet')).toHaveCount(2);
  await expect(page.locator('svg.sheet rect.margin').first()).toBeVisible();
  // One rectangular sheet size: the fixed-sheet search ran, so there is no note.
  await expect(page.locator('.search-note')).toHaveCount(0);
});

test('a capped sheet count fails in place-all mode and fills by area or priority', async ({ page }) => {
  const sheet = await setUp(page, [example('parts.svg')], { 'parts-2': 40, 'parts-3': 2 }, 100, 100, 3);
  await sheet.getByLabel('Count').fill('1');
  await page.getByLabel('Edge spacing').fill('0');
  await page.getByRole('button', { name: 'Nest' }).click();
  await expect(page.getByRole('alert')).toBeVisible({ timeout: 90_000 });
  await page.getByLabel('Goal').selectOption('fill_area');
  await nest(page);
  const placed = (await page.locator('.summary div', { hasText: 'Placed' }).locator('dd').innerText()).split('/');
  expect(Number(placed[0])).toBeLessThan(42);
  expect(Number(placed[1])).toBe(42);
  await page.getByLabel('Goal').selectOption('fill_priority');
  await page.locator('table.parts tbody tr', { hasText: 'parts-3' }).locator('input[type=number]').nth(1).fill('10');
  await nest(page);
  const saved = await project(page);
  expect(saved.request.sheets[0].count).toBe(1);
  expect(saved.result.layout.placements.filter((p) => p.part_id === 'parts-3')).toHaveLength(2);
});

test('a fill by priority keeps the important parts and says which ones have no room', async ({ page }) => {
  // One bracket at 2 and 40 washers at 1: without the bracket there is room for washers that add up to more.
  const sheet = await setUp(page, [example('parts.svg')], { 'parts-2': 40, 'parts-3': 1 }, 100, 100, 3);
  const hint = page.getByText('Parts with a higher number go first.');
  await expect(hint).toHaveCount(0);
  await page.getByLabel('Goal').selectOption('fill_priority');
  await expect(hint).toContainText('Set Count under Sheets');
  await sheet.getByLabel('Count').fill('1');
  await expect(hint).not.toContainText('Set Count');
  const priority = page.getByLabel('Priority of parts-3');
  await priority.fill('2');
  await nest(page);
  const placed = async (id: string) => (await project(page)).result.layout.placements.filter((p) => p.part_id === id).length;
  expect(await placed('parts-3')).toBe(1);
  await expect(page.getByText('Found no room for')).toHaveCount(0);
  await page.getByLabel('Quantity of parts-3').fill('30');
  await nest(page);
  const room = await placed('parts-3');
  expect(room).toBeGreaterThan(1);
  await expect(page.getByText(`Found no room for bracket (parts-3) × ${30 - room}.`)).toBeVisible();
});

test('small parts are placed inside the holes of larger parts', async ({ page }) => {
  // The frame nearly fills the only sheet; the washers fit only in its window.
  const sheet = await setUp(page, [example('parts.svg')], { 'parts-1': 1, 'parts-2': 2 }, 90, 70, 3);
  await sheet.getByLabel('Margin').fill('0');
  await sheet.getByLabel('Count').fill('1');
  await nest(page);
  await expect(page.locator('.summary')).toContainText('3/3');
  expect(await metric(page, 'In holes')).toBeGreaterThanOrEqual(2);
});

test('common-line allows two inserts in a frame when hole placement is enabled', async ({ page }) => {
  const sheet = await setUp(page, [example('parts.svg')], { 'parts-1': 1, 'parts-2': 2 }, 90, 70);
  await sheet.getByLabel('Margin').fill('0');
  await sheet.getByLabel('Count').fill('1');
  await page.getByLabel('Common-line cutting', { exact: true }).check();
  await expect(page.getByLabel('Nest parts inside holes')).not.toBeChecked();
  await page.getByLabel('Nest parts inside holes').check();
  await page.getByLabel('Search for more shared cuts').check();
  await page.getByLabel('Kerf mm', { exact: true }).fill('0.2');
  await nest(page);
  expect(await metric(page, 'In holes')).toBe(2);
  expect((await project(page)).request.common_line?.allow_part_in_hole).toBe(true);
});

test('a remnant outline from a drawing is used as the sheet', async ({ page }) => {
  const sheet = await setUp(page, [example('parts.svg')], { 'parts-4': 12 }, 600, 400);
  await sheet.getByLabel('Remnant outline for sheet size 1').setInputFiles(fixture('remnant-l.svg'));
  await expect(sheet.getByText('Remnant outline')).toBeVisible();
  await expect(sheet.getByLabel('Width')).toHaveValue('150');
  await expect(sheet.getByLabel('Height')).toHaveValue('150');
  await sheet.getByLabel('Count').fill('1');
  await nest(page);
  await expect(page.locator('.summary')).toContainText('12/12');
  await expect(page.locator('svg.sheet path.stock')).toHaveCount(1);
  // The fixed-sheet search needs a rectangle: the app says why the general
  // search ran, as report.json and the MCP reply do.
  await expect(page.locator('.search-note')).toContainText('one rectangular stock size');
});

test('a prearranged drawing keeps CUT parts separate from its SHEET boundary', async ({ page }) => {
  const source = fileURLToPath(new URL('../../crates/core/tests/fixtures/prearranged-sheet.svg', import.meta.url));
  const sheet = await setUp(page, [source], { 'prearranged-sheet-1': 1, 'prearranged-sheet-2': 1 }, 600, 400, 1);
  await expect(page.locator('table.parts tbody tr')).toHaveCount(2);
  await sheet.getByLabel('Imported sheet outline for sheet size 1').selectOption('prearranged-sheet-sheet-1');
  await expect(sheet.getByLabel('Width')).toHaveValue('200');
  await expect(sheet.getByLabel('Height')).toHaveValue('100');
  await sheet.getByLabel('Count').fill('1');
  await nest(page);
  await expect(page.locator('.summary')).toContainText('2/2');
  await expect(page.locator('svg.sheet path.stock')).toHaveCount(1);
  // The stock-file picker also prefers SHEET, even though CUT is the normal
  // part-selection default for this same drawing.
  await sheet.getByRole('button', { name: 'Use the full rectangle for sheet size 1' }).click();
  await sheet.getByLabel('Width').fill('600');
  await sheet.getByLabel('Remnant outline for sheet size 1').setInputFiles(source);
  await expect(sheet.getByLabel('Width')).toHaveValue('200');
  await expect(sheet.getByLabel('Height')).toHaveValue('100');
});

test('rotation lists, steps, free rotation, mirroring and spacing reach the solver', async ({ page }) => {
  await setUp(page, [example('parts.svg')], { 'parts-1': 1, 'parts-2': 4, 'parts-3': 4, 'parts-4': 6 }, 250, 200);
  await page.getByLabel('Rotations of parts-4').selectOption('0/180° (grain)');
  await page.getByLabel('Rotations of parts-3').selectOption('Every 15°');
  await page.getByLabel('Rotations of parts-2').selectOption('Free');
  await page.getByLabel('Rotations of parts-1').selectOption('Fixed 0°');
  await page.getByLabel('Allow mirroring parts-3').check();
  await page.getByLabel('Part spacing').fill('3');
  await page.getByLabel('Edge spacing').fill('4');
  await nest(page);
  await expect(page.locator('.summary')).toContainText('15/15');
  const saved = await project(page);
  expect(saved.request.spacing_mm).toBe(3);
  expect(saved.request.edge_spacing_mm).toBe(4);
  const onStep = (r: number, step: number) => {
    const k = r / ((step * Math.PI) / 180);
    return Math.abs(k - Math.round(k)) < 1e-6;
  };
  for (const p of saved.result.layout.placements) {
    const r = p.transform.rotation_radians;
    if (p.part_id === 'parts-4') expect(onStep(r, 180)).toBe(true);
    if (p.part_id === 'parts-3') expect(onStep(r, 15)).toBe(true);
    if (p.part_id === 'parts-1') expect(onStep(r, 360)).toBe(true);
    if (p.part_id !== 'parts-3') expect(p.transform.mirrored).toBe(false);
  }
});

test('hundreds of copies of a part', async ({ page }) => {
  await setUp(page, [example('parts.svg')], { 'parts-1': 1, 'parts-4': 300 }, 600, 400, 8);
  await nest(page);
  await expect(page.locator('.summary')).toContainText('301/301');
});

test('shop quote, offcut remnant round-trip, saved sheet presets, and large-job quick-start hint', async ({ page }) => {
  const sheet = await setUp(page, [example('parts.svg')], { 'parts-3': 4 }, 400, 300, 2);

  // 1) Save a custom sheet preset and verify it appears in the preset selector.
  await sheet.getByRole('button', { name: 'Save preset', exact: true }).click();
  await expect(page.getByLabel('Add a sheet size')).toContainText('Saved 400×300 (m5)');

  // 2) Verify large-job Quick initial layout suggestion appears at >= 1000 copies and restores cleanly.
  await page.getByLabel('Quantity of parts-3').fill('1000');
  await expect(page.locator('.large-job-hint')).toContainText('Quick initial layout');
  await page.getByRole('button', { name: 'Enable Quick initial layout', exact: true }).click();
  await expect(page.getByLabel('Quick initial layout', { exact: true })).toBeChecked();
  await page.getByLabel('Quantity of parts-3').fill('4');
  await page.getByLabel('Quick initial layout', { exact: true }).uncheck();

  // 3) Nest, inspect Cut summary & quote panel, configure shop pricing, and download CSV.
  await nest(page);
  const quotePanel = page.locator('.quote-report');
  await expect(quotePanel).toBeVisible();
  await expect(quotePanel.locator('summary')).toContainText('m cut');
  await expect(quotePanel.locator('summary')).toContainText('pierces');
  await quotePanel.locator('summary').click();
  await page.getByLabel('Sheet cost', { exact: true }).fill('25');
  await page.getByLabel('Cut speed mm per min', { exact: true }).fill('1200');
  await page.getByLabel('Pierce seconds', { exact: true }).fill('1');
  await page.getByLabel('Machine rate per hour', { exact: true }).fill('60');
  await page.getByLabel('Setup cost', { exact: true }).fill('5');
  await page.getByLabel('Quote currency', { exact: true }).fill('GBP');
  await page.getByLabel('Credit reusable trailing offcut', { exact: true }).check();
  await expect(quotePanel.locator('.quote-totals')).toContainText('Total GBP');
  await expect(quotePanel.locator('.quote-totals')).toContainText('offcut credit');
  const [csvFile] = await Promise.all([
    page.waitForEvent('download'),
    page.getByRole('button', { name: 'Download quote CSV', exact: true }).click(),
  ]);
  const csvText = readFileSync(await csvFile.path(), 'utf8');
  expect(csvText).toContain('TOTAL,');

  // 4) Closed-loop offcut export: download Offcut SVG and re-import as a remnant sheet!
  const [offcutFile] = await Promise.all([
    page.waitForEvent('download'),
    page.getByRole('button', { name: 'Offcut SVG', exact: true }).first().click(),
  ]);
  const offcutPath = await offcutFile.path();
  const offcutSvg = readFileSync(offcutPath, 'utf8');
  expect(offcutSvg).toContain('id="SHEET"');
  await sheet.getByLabel('Remnant outline for sheet size 1').setInputFiles({
    name: offcutFile.suggestedFilename(),
    mimeType: 'image/svg+xml',
    buffer: Buffer.from(offcutSvg, 'utf8'),
  });
  await expect(page.locator('.sheet-messages')).toContainText('Sheet size 1:');
  await nest(page);
  await expect(page.locator('.summary')).toContainText('4/4');
});

test('an offcut line goes into the files, the price and the saved job, and changes no placement', async ({ page }) => {
  await setUp(page, [example('parts.svg')], { 'parts-1': 2 }, 300, 400, 1);
  await nest(page);
  const save = async (name: string) => {
    const [file] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name, exact: true }).click()]);
    return file.path();
  };
  const layer = (dxf: string) => dxf.split('\n8\nOFFCUT\n').length - 1;
  const line = page.locator('.sheets polyline.offcut-line'), summary = page.locator('.quote-report summary');
  await expect(summary).toContainText('4 pierces');
  const before = readFileSync(await save('DXF'), 'utf8'), plain = await project(page);
  expect(layer(before)).toBe(0);
  expect(plain).not.toHaveProperty('offcutLine');

  await page.getByLabel(/^Offcut line/).check();
  await expect(line).toHaveCount(1);
  await expect(summary).toContainText('5 pierces');
  await expect(page.locator('.sheets figcaption .usage')).toHaveText('offcut 300 × 329 mm');
  expect(layer(readFileSync(await save('DXF'), 'utf8'))).toBe(1);
  await page.getByLabel('Distance from parts').fill('12');
  await page.getByLabel('Line shape').selectOption('stepped');
  await expect(page.locator('.sheets figcaption .usage')).toContainText('offcut up to 300 × ');
  const zip = await save('Download all sheets (ZIP)');
  expect(zipEntry(zip, /sheet-0\.dxf$/)).toContain('\nLWPOLYLINE\n');
  expect(layer(zipEntry(zip, /sheet-0\.dxf$/))).toBe(1);
  expect(zipEntry(zip, /sheet-0\.svg$/)).toContain('<g id="OFFCUT"');
  // The files on the stick match the job with its line, and the ones without it do not.
  await page.getByRole('button', { name: 'Check sheet files' }).click();
  await page.getByRole('dialog').getByLabel('Sheets ZIP', { exact: true }).setInputFiles(zip);
  await expect(page.getByRole('dialog')).toContainText('files match');
  await page.keyboard.press('Escape');

  const archive = await save('Project ZIP');
  const saved: Project & ProjectFile = JSON.parse(zipEntry(archive, 'project.json'));
  expect(saved.offcutLine).toEqual({ shape: 'stepped', gap_mm: 12 });
  expect(saved.request).toEqual(plain.request);
  expect(saved.result.layout).toEqual(plain.result.layout);
  // A distance that no file can have is refused beside its box, and the files are without the line.
  await page.getByLabel('Distance from parts').fill('0');
  await expect(page.locator('.offcut-line-options .error')).toHaveText('Enter a distance from 0.1 to 1000 mm.');
  await expect(line).toHaveCount(0);
  await page.getByLabel(/^Offcut line/).uncheck();
  expect(readFileSync(await save('DXF'), 'utf8')).toBe(before);

  page.on('dialog', (dialog) => dialog.accept());
  await page.locator('input[accept=".zip"]').setInputFiles(archive);
  await expect(page.getByLabel(/^Offcut line/)).toBeChecked();
  await expect(page.getByLabel('Line shape')).toHaveValue('stepped');
  await expect(line).toHaveCount(1);
});

test('a sheet without room for an offcut line says so, and a LightBurn project has none', async ({ page }) => {
  // One 80 x 60 frame fills the sheet but for its margins.
  await setUp(page, [example('parts.svg')], { 'parts-1': 1 }, 96, 76, 1);
  await nest(page);
  await page.getByLabel(/^Offcut line/).check();
  await expect(page.locator('.sheets figcaption .usage')).toHaveText('No offcut line: no piece of at least 50 mm would come off.');
  await expect(page.locator('.offcut-line')).toHaveCount(0);

  page.on('dialog', (dialog) => dialog.accept());
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await page.locator('.drop input[type=file]').setInputFiles(fileURLToPath(new URL('../../crates/core/tests/fixtures/roundtrip.lbrn2', import.meta.url)));
  await expect(page.locator('table.parts tbody tr').first()).toBeVisible();
  await page.getByLabel('Time').fill('1');
  await nest(page);
  await expect(page.getByRole('button', { name: 'LightBurn', exact: true })).toBeVisible();
  await expect(page.getByLabel(/^Offcut line/)).toHaveCount(0);
  // The choice made before does not stand in the way of the project's own file.
  const [zip] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Download all sheets (ZIP)' }).click()]);
  expect(zipEntry(await zip.path(), /\.lbrn2$/)).not.toContain('OFFCUT');
});
