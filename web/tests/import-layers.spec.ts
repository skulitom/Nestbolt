import { expect, test } from '@playwright/test';
import { readFileSync } from 'node:fs';
import type { Project } from '../src/types.js';
import { unzip } from '../src/zip.js';

test('a custom stock layer is offered separately from the cut selection', async ({ page }) => {
  await page.goto('/');
  const source = readFileSync(new URL('../../crates/core/tests/fixtures/prearranged-sheet.svg', import.meta.url), 'utf8').replace('id="SHEET"','id="MATERIAL"');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'custom.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(source) });
  await expect(page.locator('table.parts tbody tr')).toHaveCount(2);
  await expect(page.getByLabel('Imported sheet outline for sheet size 1')).toHaveCount(0);
  await page.getByText('Layers and colours — custom.svg').click();
  await page.getByLabel('Sheet layer MATERIAL in custom.svg', { exact: true }).check();
  await page.getByRole('button', { name: 'Apply import options' }).click();
  await page.getByLabel('Imported sheet outline for sheet size 1').selectOption('custom-sheet-1');
  await expect(page.locator('table.parts tbody tr')).toHaveCount(2);
  await expect(page.locator('fieldset.sheet-row').first().getByLabel('Width')).toHaveValue('200');
  await expect(page.locator('fieldset.sheet-row').first().getByLabel('Height')).toHaveValue('100');
});

test('closed retraced holes survive cleanup with a visible warning', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'closed-retrace.svg', mimeType: 'image/svg+xml',
    buffer: readFileSync(new URL('../../crates/core/tests/fixtures/closed-retrace.svg', import.meta.url)) });
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  const message = 'retained 2 overlapping segment pair(s) to keep closed paths connected';
  await expect(page.locator('.warnings')).toContainText(message);
  const [archive] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP' }).click()]);
  const files = unzip(readFileSync(await archive.path()));
  const project: Project = JSON.parse(new TextDecoder().decode(files.get('project.json')));
  const library = project.library!;
  const overlap = library.warnings.findIndex(warning => warning.includes(message));
  expect(overlap).toBeGreaterThanOrEqual(0);
  expect(library.imports?.[0].report.entries?.[overlap]).toEqual({
    kind: 'overlaps_kept', sources: [{ layer: '0', entity: 'path' }, { layer: '0', entity: 'path' }],
  });
});

test('legacy DXF text keeps layer names and offers an explicit inches choice', async ({ page }) => {
  await page.goto('/');
  const dxf = '0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\nCUT_Ø\n70\n1\n90\n4\n10\n0\n20\n0\n10\n20\n20\n0\n10\n20\n20\n10\n10\n0\n20\n10\n0\nENDSEC\n0\nEOF\n';
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'legacy.dxf', mimeType: 'application/dxf', buffer: Buffer.from(dxf, 'latin1') });
  await expect(page.getByLabel('Layer CUT_Ø in legacy.dxf', { exact: true })).toBeChecked();
  await expect(page.locator('table.parts tbody tr')).toContainText('2.0 cm²');
  await expect(page.locator('.warnings')).toContainText('this may be an inches drawing');
  await page.getByLabel('DXF units when missing — legacy.dxf').selectOption('25.4');
  await page.getByRole('button', { name: 'Apply import options' }).click();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await expect(page.locator('table.parts tbody tr')).toContainText('1290.3 cm²');
});

test('cleanup shows duplicate, zero-length and overlap counts', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'cleanup.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg width="100mm" viewBox="0 0 100 100"><path d="M0 0 H12 M8 0 H20 V20 H0 V0 M20 0 V20 M0 0 L0 0"/></svg>') });
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await expect(page.locator('.import-channels')).toContainText('1 duplicate segments removed; 1 zero-length segments removed; 1 collinear overlaps merged');
});

test('layer and colour choices retain counts and replace the selected parts', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'layers.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg width="100mm" viewBox="0 0 100 100"><g id="CUT" stroke="black"><rect width="20" height="20"/></g><g id="SCORE" stroke="red"><rect x="40" width="10" height="10"/><text>label</text></g></svg>') });
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await expect(page.getByLabel('Layer CUT in layers.svg', { exact: true })).toBeChecked();
  await expect(page.getByLabel('Layer SCORE in layers.svg', { exact: true })).not.toBeChecked();
  await expect(page.locator('.import-channels')).toContainText('2 entities');
  // Closed while the import needs no choice, and it stays as the user leaves it.
  await page.getByText('Layers and colours — layers.svg (2 layers, 2 colours)').click();
  await page.getByLabel('Layer CUT in layers.svg', { exact: true }).uncheck();
  await page.getByLabel('Layer SCORE in layers.svg', { exact: true }).check();
  await page.getByRole('button', { name: 'Apply import options' }).click();
  await expect(page.locator('table.parts tbody tr')).toContainText('1.0 cm²');
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await page.getByRole('button', { name: 'Use automatic selection for layers.svg' }).click();
  await page.getByLabel('Colour #000000 in layers.svg', { exact: true }).check();
  await page.getByLabel('Colour #ff0000 in layers.svg', { exact: true }).uncheck();
  await page.getByRole('button', { name: 'Apply import options' }).click();
  await expect(page.locator('table.parts tbody tr')).toContainText('4.0 cm²');
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
});

test('open-only drawings still expose the inventory and gap repair', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'open.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg width="100mm" viewBox="0 0 100 100"><g id="CUT"><path d="M0 0 H20 V20 H0 V0.2"/></g></svg>') });
  await expect(page.getByLabel('Layer CUT in open.svg', { exact: true })).toBeVisible();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(0);
  await page.getByLabel('Close larger gaps').check();
  await page.getByLabel('Close gaps up to (mm)').fill('0.2');
  await page.getByRole('button', { name: 'Apply import options' }).click();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
});

test('an engraving layer has one use, and its lines and text stay with the part', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'plate.dxf', mimeType: 'application/dxf',
    buffer: readFileSync(new URL('../../crates/core/tests/fixtures/engraved-plate.dxf', import.meta.url)) });
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await expect(page.locator('.warnings').last()).toContainText('for engraving if it is engraved');
  await page.getByText('Layers and colours — plate.dxf').click();
  await expect(page.getByLabel('Engraving layer CUT in plate.dxf', { exact: true })).toHaveCount(0);
  const etch = page.getByLabel('Engraving layer ETCH in plate.dxf', { exact: true });
  await etch.check();
  // One layer has one use.
  const cut = page.getByLabel('Layer ETCH in plate.dxf', { exact: true });
  await cut.check();
  await expect(etch).not.toBeChecked();
  await etch.check();
  await expect(cut).not.toBeChecked();
  await page.getByRole('button', { name: 'Apply import options' }).click();
  await expect(page.locator('.warnings').last()).toContainText('14 of them on engraving layers in DXF exports too');
  const [archive] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP' }).click()]);
  const files = unzip(readFileSync(await archive.path()));
  const project: Project = JSON.parse(new TextDecoder().decode(files.get('project.json')));
  expect(project.library!.parts).toHaveLength(1);
  expect(project.library!.parts[0].holes).toHaveLength(0);
  expect(JSON.stringify(project.library).match(/"layer":"ETCH"/g)?.length).toBeGreaterThanOrEqual(14);
});

test('a drawing without layers is engraved by colour, and all of its text by one tick', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'tag.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="70mm" height="30mm" viewBox="0 0 70 30"><rect x="1" y="1" width="68" height="28" fill="none" stroke="#000"/><path d="M10 24H60" stroke="#f00"/><text x="16" y="19" font-size="9">No. 12</text></svg>') });
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await expect(page.locator('.warnings').last()).toContainText('1 text element(s) will be missing from DXF exports');
  await page.getByText(/^Layers and colours — tag\.svg/).click();
  await page.getByLabel('Engraving colour #ff0000 in tag.svg', { exact: true }).check();
  await expect(page.getByLabel('Engrave open lines in tag.svg', { exact: true })).not.toBeChecked();
  const text = page.getByLabel('Engrave all text in tag.svg', { exact: true });
  await text.check();
  await page.getByRole('button', { name: 'Apply import options' }).click();
  await expect(page.locator('.warnings').last()).toContainText('2 of them on engraving layers in DXF exports too');
  await expect(page.locator('.warnings').last()).not.toContainText('missing from DXF exports');
  await expect(text).toBeChecked();
  const [archive] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP' }).click()]);
  const project = new TextDecoder().decode(unzip(readFileSync(await archive.path())).get('project.json'));
  expect(project).toMatch(/"layer": ?"ENGRAVE-TEXT"/);
  expect(project).toMatch(/"layer": ?"ENGRAVE-WAS-FF0000"/);
});

test('a sheet marked Use first gets a count and is filled before the others', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'square.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg width="20mm" height="20mm" viewBox="0 0 20 20"><rect width="20" height="20"/></svg>') });
  await page.getByLabel(/^Quantity/).first().fill('6');
  await expect(page.getByLabel('Use sheet size 1 first')).toHaveCount(0);
  await page.getByLabel('Add a sheet size').selectOption({ index: 1 });
  const second = page.locator('fieldset.sheet-row').nth(1);
  await second.getByLabel('Width').fill('60');
  await second.getByLabel('Height').fill('60');
  await second.getByLabel('Use sheet size 2 first').check();
  await expect(second.getByLabel('Count')).toHaveValue('1');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Project ZIP' })).toBeEnabled({ timeout: 60_000 });
  await expect(async () => {
    const [archive] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP' }).click()]);
    const project: Project = JSON.parse(new TextDecoder().decode(unzip(readFileSync(await archive.path())).get('project.json')));
    expect(JSON.stringify(project)).toContain('"stock_id":"sheet-type-2"');
  }).toPass({ timeout: 60_000 });
  // Without a count there is no number of sheets to fill.
  await second.getByLabel('Count').fill('');
  await second.getByLabel('Count').blur();
  await expect(second.getByLabel('Use sheet size 2 first')).not.toBeChecked();
});
