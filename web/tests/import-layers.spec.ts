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
  await expect(page.getByRole('group', { name: 'Size of legacy.dxf' })).toContainText('if it was drawn in inches');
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
  await expect(page.getByRole('group', { name: 'Engraving' })).toContainText('in plate.dxf are not cut, and will be missing from the DXF and SVG files.');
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
  const missing = page.getByRole('group', { name: 'Engraving' });
  await expect(missing).toContainText('1 text and 1 open line in tag.svg are not cut, and will be missing from the DXF files.');
  await expect(page.locator('.warnings')).toHaveCount(0);
  await page.getByText(/^Layers and colours — tag\.svg/).click();
  await page.getByLabel('Engraving colour #ff0000 in tag.svg', { exact: true }).check();
  await expect(page.getByLabel('Engrave open lines in tag.svg', { exact: true })).not.toBeChecked();
  const text = page.getByLabel('Engrave all text in tag.svg', { exact: true });
  await text.check();
  await page.getByRole('button', { name: 'Apply import options' }).click();
  await expect(page.locator('.warnings').last()).toContainText('2 of them on engraving layers in DXF exports too');
  await expect(text).toBeChecked();
  const [archive] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP' }).click()]);
  const project = new TextDecoder().decode(unzip(readFileSync(await archive.path())).get('project.json'));
  expect(project).toMatch(/"layer": ?"ENGRAVE-TEXT"/);
  expect(project).toMatch(/"layer": ?"ENGRAVE-WAS-FF0000"/);
});

test('one button engraves the text and lines of a drawing, keeps the quantity and draws them', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'plate.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="40mm" viewBox="0 0 80 40"><rect x="1" y="1" width="78" height="38" fill="none" stroke="#000"/><path d="M20 24H70" fill="none" stroke="#000"/><text x="20" y="18" font-size="8">No. 3</text></svg>') });
  await page.getByLabel('Quantity of plate-1').fill('4');
  await page.getByLabel('Allow mirroring plate-1').check();
  await expect(page.locator('.engraving path')).toHaveCount(0);
  await page.getByRole('button', { name: 'Engrave them' }).click();
  await expect(page.getByRole('group', { name: 'Engraving' })).toHaveCount(0);
  await expect(page.getByLabel('Quantity of plate-1')).toHaveValue('4');
  await expect(page.getByLabel('Allow mirroring plate-1')).not.toBeChecked();
  // In the list and beside "4 parts ready".
  await expect(page.locator('.thumb .engraving path')).toHaveCount(4);
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.locator('svg.sheet use.engraving')).toHaveCount(4, { timeout: 30_000 });
  // The lettering lies on its part, whatever way that is turned.
  const inside = await page.locator('svg.sheet').first().evaluate((svg) => {
    const box = (e: Element) => e.getBoundingClientRect();
    const parts = Array.from(svg.querySelectorAll('use.part')).map(box);
    return Array.from(svg.querySelectorAll('use.engraving')).map(box).every((m) => m.width > 0
      && parts.some((p) => m.left >= p.left && m.right <= p.right && m.top >= p.top && m.bottom <= p.bottom));
  });
  expect(inside).toBe(true);
});

test('before Engrave is pressed the app says that Chinese text stays text', async ({ page }) => {
  const slow = { timeout: 60_000 };
  const sign = { name: 'sign.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="40mm" viewBox="0 0 80 40"><rect width="80" height="40" fill="none" stroke="#000"/><text x="20" y="18" font-size="8">法兰盘</text></svg>') };
  await page.goto('/?lang=zh');
  await page.locator('.drop input[type=file]').setInputFiles(sign);
  await expect(page.locator('.engrave')).toContainText('文字将变为普通单线。Nestbolt 无法绘制的文字（如中文）仍为文字。', slow);
  const sentence = 'Text that Nestbolt cannot draw, such as Chinese, stays text. From an SVG drawing it is then missing in the DXF files: convert it to paths first.';
  const dxf = { name: 'sign.dxf', mimeType: 'image/vnd.dxf', buffer: Buffer.from(['0', 'SECTION', '2', 'HEADER', '9', '$ACADVER', '1', 'AC1021',
    '9', '$INSUNITS', '70', '4', '0', 'ENDSEC', '0', 'SECTION', '2', 'ENTITIES', '0', 'LWPOLYLINE', '8', 'CUT', '90', '4', '70', '1',
    ...[[0, 0], [80, 0], [80, 40], [0, 40]].flatMap(([x, y]) => ['10', x, '20', y]),
    '0', 'TEXT', '8', 'NAMES', '10', '20', '20', '18', '40', '8', '1', '法兰盘', '0', 'ENDSEC', '0', 'EOF', ''].join('\n')) };
  // What the sentence says of each kind is so in the files that are cut.
  for (const [drawing, inDxf] of [[sign, false], [dxf, true]] as const) {
    await page.goto('/');
    await page.locator('.drop input[type=file]').setInputFiles(drawing);
    await expect(page.getByRole('group', { name: 'Engraving' })).toContainText(sentence, slow);
    await page.getByRole('button', { name: 'Engrave it' }).click();
    await expect(page.locator('.warnings').first()).toContainText('Nestbolt cannot draw', slow);
    await expect(page.locator('.thumb .engraving path')).toHaveCount(0);
    await page.getByText(`Layers and colours — ${drawing.name}`).click();
    await expect(page.getByRole('group', { name: 'Engraving, pockets and drilling' })).toContainText(sentence);
    await page.getByLabel('Time').fill('1');
    await page.getByRole('button', { name: 'Nest', exact: true }).click();
    const save = async (format: string) => {
      const [file] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: format, exact: true }).first().click()]);
      return readFileSync(await file.path(), 'utf8');
    };
    await expect(page.getByRole('button', { name: 'DXF', exact: true })).toHaveCount(1, slow);
    expect((await save('DXF')).includes('\nTEXT\n'), drawing.name).toBe(inDxf);
    expect(await save('SVG'), drawing.name).toContain('法兰盘');
  }
});

test('a sheet marked Use first gets a count and is filled before the others', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'square.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg width="20mm" height="20mm" viewBox="0 0 20 20"><rect width="20" height="20"/></svg>') });
  await page.getByLabel(/^Quantity/).first().fill('6');
  await expect(page.getByLabel('Use sheet size 1 first')).toHaveCount(0);
  await page.getByLabel('Add a sheet size').selectOption('Diode laser 300×200');
  const second = page.locator('fieldset.sheet-row').nth(1);
  await second.getByLabel('Width').fill('60');
  await second.getByLabel('Height').fill('60');
  await second.getByLabel('Use sheet size 2 first').check();
  await expect(second.getByLabel('Count')).toHaveValue('1');
  await page.getByLabel('Time').fill('2');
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

test('a drawing without a real size asks for it, and one click sets it', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles([
    { name: 'plate.svg', mimeType: 'image/svg+xml', buffer: Buffer.from('<svg id="a" data-name="Layer 1" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 200"><rect width="288" height="144"/></svg>') },
    { name: 'sized.svg', mimeType: 'image/svg+xml', buffer: Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="30mm" height="20mm" viewBox="0 0 30 20"><rect width="30" height="20"/></svg>') },
  ]);
  const size = page.getByRole('group', { name: 'Size of plate.svg' });
  await expect(size).toContainText('It looks like an Adobe Illustrator drawing');
  await expect(page.getByRole('group', { name: 'Size of sized.svg' })).toHaveCount(0);
  await expect(page.locator('.warnings')).toHaveCount(0);
  await expect(page.locator('table.parts')).toContainText('76.2 × 38.1 mm');
  await page.getByLabel('Quantity of plate-1').fill('3');
  await size.getByRole('button', { name: '101.6 mm' }).click();
  await expect(size).toHaveCount(0);
  await expect(page.locator('table.parts')).toContainText('101.6 × 50.8 mm');
  await expect(page.locator('table.parts')).toContainText('30 × 20 mm');
  await expect(page.getByLabel('Quantity of plate-1')).toHaveValue('3');
  // The answer holds for the next version of the drawing.
  const px = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="300px" viewBox="0 0 300 200"><rect width="288" height="144"/></svg>');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'plate.svg', mimeType: 'image/svg+xml', buffer: px });
  await expect(page.locator('.import-channels summary')).toHaveCount(1);
  await expect(page.locator('table.parts')).toContainText('101.6 × 50.8 mm');
  await expect(size).toHaveCount(0);
  await expect(page.locator('.warnings')).toHaveCount(0);
  // Keeping the size as read only settles the question.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'plate.svg', mimeType: 'image/svg+xml', buffer: px });
  await size.getByRole('button', { name: '76.2 mm' }).click();
  await expect(size).toHaveCount(0);
  await expect(page.locator('table.parts')).toContainText('76.2 × 38.1 mm');
});

test('drawings made alike share one question about their size', async ({ page }) => {
  await page.goto('/');
  const drawing = (name: string, width: number) => ({ name, mimeType: 'image/svg+xml',
    buffer: Buffer.from(`<svg data-name="Layer 1" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 200"><rect width="${width}" height="144"/></svg>`) });
  await page.locator('.drop input[type=file]').setInputFiles([drawing('small.svg', 180), drawing('large.svg', 288)]);
  await expect(page.locator('.guessed-size')).toHaveCount(1);
  await expect(page.locator('.guessed-size')).toContainText('2 drawings do not say how big they are. They look like Adobe Illustrator drawings');
  await expect(page.locator('.guessed-size')).toContainText('How long is the largest part in large.svg?');
  await page.getByRole('button', { name: '101.6 mm' }).click();
  await expect(page.locator('table.parts')).toContainText('101.6 × 50.8 mm');
  await expect(page.locator('table.parts')).toContainText('63.5 × 50.8 mm');
  await expect(page.locator('.guessed-size')).toHaveCount(0);
});

test('a file of another kind says how to get a drawing out of it', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'part.pdf', mimeType: 'application/pdf', buffer: Buffer.from('%PDF-1.4') });
  await expect(page.getByRole('alert')).toContainText('save it as SVG with its page size in mm');
});
