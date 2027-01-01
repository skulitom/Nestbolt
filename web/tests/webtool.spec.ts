import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { isSvgDocument, parseBedSize, webToolHost } from '../src/webtool.js';

const design = readFileSync(new URL('./fixtures/lightburn-design.svg', import.meta.url), 'utf8');
const bed = '?bed_width=400&bed_height=300';
const firstSheet = (page: Page) => page.locator('fieldset.sheet-row').first();
const parts = (page: Page) => page.locator('table.parts tbody tr');

test('both bed dimensions must be numbers within the sheet limits', () => {
  expect(parseBedSize('?bed_width=304.8&bed_height=100000')).toEqual({ width_mm: 304.8, height_mm: 100000 });
  expect(parseBedSize('?bed_width=1&bed_height=1')).toEqual({ width_mm: 1, height_mm: 1 });
  for (const width of ['', '{bed_width}', '400mm', '0x10', 'NaN', 'Infinity', '1e999', '-1', '0', '0.9', '100001'])
    expect(parseBedSize(`?bed_width=${width}&bed_height=300`), width).toBeNull();
  expect(parseBedSize('?bed_width=400')).toBeNull();
  expect(parseBedSize('?bed_width=400&bed_height={bed_height}')).toBeNull();
});

test('host detection requires the final product and version token', () => {
  expect(webToolHost('Mozilla/5.0 LightBurn/2.3.00')).toEqual({ product: 'LightBurn', version: '2.3.00' });
  expect(webToolHost('MillMage/1.0.00')).toEqual({ product: 'MillMage', version: '1.0.00' });
  for (const ua of ['Mozilla/5.0', 'LightBurn/2.3.00 Firefox/150', 'NotLightBurn/2.3.00', 'MillMage/'])
    expect(webToolHost(ua)).toBeNull();
});

test('SVG text can start with XML declarations, comments and a doctype', () => {
  expect(isSvgDocument(design)).toBe(true);
  expect(isSvgDocument(' \n<?xml version="1.0"?>\n<!-- header -->\n<!DOCTYPE svg [<!ENTITY mm "mm">]>\n<!-- drawing --><svg/>')).toBe(true);
  expect(isSvgDocument('<?xml-stylesheet href="a.css"?>\n<svg:svg xmlns:svg="http://www.w3.org/2000/svg"/>')).toBe(true);
  expect(isSvgDocument(design + '\n<!-- exported -->\n<?done?>\n')).toBe(true);
  for (const text of ['a note', '<svg-icon/>', '<html><svg/></html>', '<!-- <svg/> -->', '<!-- one --><html/><!-- two --><svg/>',
    '<svg width is set in the file', '<svg:rect/>', '<svg width="20">', '<svg><path d="M0 0"/>'])
    expect(isSvgDocument(text)).toBe(false);
});

test('the address sizes only the initial sheet, and saved sheets keep their sizes', async ({ page }) => {
  await page.goto('/' + bed);
  const sheet = firstSheet(page);
  await expect(sheet.getByLabel('Width')).toHaveValue('400');
  await expect(sheet.getByLabel('Height')).toHaveValue('300');
  await expect(sheet.getByLabel('Margin')).toHaveValue('5');
  await page.getByLabel('Add a sheet size').selectOption('Diode laser 300×200');
  await page.getByRole('button', { name: 'Remove sheet size 1', exact: true }).click();
  await page.getByLabel('Project name').fill('Diode bed');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  // The list names the project once it is stored; a reload before that loses it.
  await expect(page.getByLabel('Open saved project').locator('option', { hasText: 'Diode bed' })).toHaveCount(1, { timeout: 20_000 });
  const [archive] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP' }).click()]);

  await page.reload();
  await expect(sheet.getByLabel('Width')).toHaveValue('400');
  await page.getByLabel('Open saved project').selectOption('Diode bed');
  await expect(sheet.getByLabel('Width')).toHaveValue('300');
  await expect(sheet.getByLabel('Height')).toHaveValue('200');
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await expect(sheet.getByLabel('Width')).toHaveValue('600');
  await page.locator('input[accept=".zip"]').setInputFiles(await archive.path());
  await expect(sheet.getByLabel('Width')).toHaveValue('300');
  await expect(sheet.getByLabel('Height')).toHaveValue('200');
});

test('incomplete placeholders and invalid bed values leave the blank sheet at 600 × 400', async ({ page }) => {
  for (const query of ['?bed_width={bed_width}', '?bed_width=400&bed_height=junk', '?bed_width=-1&bed_height=300']) {
    await page.goto('/' + query);
    await expect(firstSheet(page).getByLabel('Width')).toHaveValue('600');
    await expect(firstSheet(page).getByLabel('Height')).toHaveValue('400');
  }
});

for (const [product, version] of [['LightBurn', '2.3.00'], ['MillMage', '1.0.00']]) {
  test(`the Parts hint names ${product} and the return settings`, async ({ browser, baseURL }) => {
    const context = await browser.newContext({ baseURL, userAgent: `Mozilla/5.0 ${product}/${version}` });
    try {
      const page = await context.newPage();
      await page.goto('/');
      const hint = page.locator('#parts-title + p');
      await expect(hint).toContainText(`In ${product}, use Send Design to Web Tool`);
      await expect(hint).toContainText('SVG');
      await expect(hint).toContainText("Keep the file's coordinates");
      await expect(page.getByRole('link', { name: 'Download offline app (HTML)' })).toHaveCount(0);
    } finally { await context.close(); }
  });
}

test('an ordinary browser has no host hint, even with a product in the address', async ({ page }) => {
  await page.goto('/?product=lightburn');
  await expect(page.locator('#parts-title')).toBeVisible();
  await expect(page.getByText('Send Design to Web Tool', { exact: true })).toHaveCount(0);
});

// Dispatch at the focused element so editable fields receive a real bubbling paste.
function paste(page: Page, ...items: { text: string; file?: string }[]) {
  return page.evaluate(items => items.map(({ text, file }) => {
    const data = new DataTransfer();
    data.setData('text/plain', text);
    if (file) data.items.add(new File([text], file));
    const event = new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true });
    document.activeElement!.dispatchEvent(event);
    return event.defaultPrevented;
  }), items);
}

test('paste respects focus and busy imports, keeps file names and gives each raw SVG paste its own name', async ({ page, browserName }) => {
  // Firefox hands listeners an empty copy of a script-made paste event's clipboardData (probed 2026-12-18), so only a
  // real clipboard paste reaches the importer there; Chromium passes the event's data through.
  test.skip(browserName === 'firefox', 'Firefox empties the clipboardData of a script-made paste event');
  await page.goto('/');
  // Examples arrive after the app has mounted its document listener.
  await expect(page.getByRole('button', { name: 'Try an example: two finger-jointed boxes' })).toBeAttached();
  expect(await paste(page, { text: 'ordinary text' }, { file: 'notes.txt', text: 'notes' })).toEqual([false, false]);
  expect(await paste(page, { text: 'Part ID\tQty\ndesign-1\t2' })).toEqual([true]);
  await page.getByRole('button', { name: 'Remove order' }).click();
  const width = firstSheet(page).getByLabel('Width');
  await width.focus();
  expect(await paste(page, { text: design }, { text: 'design-1\t2' })).toEqual([false, false]);
  await expect(parts(page)).toHaveCount(0);
  await width.blur();
  expect(await paste(page, { text: design, file: 'design.svg' }, { text: design })).toEqual([true, true]);
  await expect(page.getByRole('alert')).toContainText('pasted-1.svg was not opened, because Nestbolt was busy.');
  await expect(parts(page)).toHaveCount(4);
  await expect(page.getByLabel('Quantity of design-1')).toBeAttached();
  expect(await paste(page, { text: 'Part ID\tQty\ndesign-1\t2' })).toEqual([true]);
  await expect(page.getByRole('dialog')).toContainText('Missing from order');
  await page.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(page.getByLabel('Quantity of design-1')).toHaveValue('1');
  expect(await paste(page, { text: design })).toEqual([true]);
  await expect(parts(page)).toHaveCount(8);
  // Not well-formed: refused before the import, so the previous paste's parts stay.
  expect(await paste(page, { text: '<svg><svg></svg>' })).toEqual([false]);
  await expect(parts(page)).toHaveCount(8);
  await expect(page.getByLabel('Quantity of pasted-2-1')).toBeAttached();
  // A second drawing that fails to import (one open path) leaves the first paste's parts alone.
  const openPath = '<svg xmlns="http://www.w3.org/2000/svg" width="10mm" height="10mm" viewBox="0 0 10 10">'
    + '<path d="M0 0 L5 5" fill="none" stroke="#000"/></svg>';
  expect(await paste(page, { text: openPath })).toEqual([true]);
  await expect(page.getByRole('alert')).toBeVisible();
  await expect(parts(page)).toHaveCount(8);
  await expect(page.getByLabel('Quantity of pasted-2-1')).toBeAttached();

  const dxf = readFileSync(new URL('../../examples/fidelity/plate-in.dxf', import.meta.url), 'utf8');
  expect(await paste(page, { text: dxf, file: 'plate.DXF' })).toEqual([true]);
  await expect(parts(page).locator('td[title^="plate.DXF#"]').first()).toBeAttached();
});

test('a pasted drawing that was not opened is named until the same drawing is pasted again', async ({ page, browserName }) => {
  test.skip(browserName === 'firefox', 'Firefox empties the clipboardData of a script-made paste event');
  const plate = (width: number) => ({ text: `<svg xmlns="http://www.w3.org/2000/svg" width="90mm" height="90mm" viewBox="0 0 90 90"><rect width="${width}" height="20"/></svg>` });
  const late = page.getByRole('alert').filter({ hasText: 'because Nestbolt was busy' });
  const patient = expect.configure({ timeout: 60_000 });
  await page.goto('/');
  await expect(page.getByRole('button', { name: 'Try an example: two finger-jointed boxes' })).toBeAttached();
  expect(await paste(page, { ...plate(40), file: 'plate.svg' }, plate(20), plate(30))).toEqual([true, true, true]);
  await patient(parts(page)).toHaveCount(1);
  await expect(late).toContainText('pasted-2.svg, pasted-1.svg were not opened');
  // Both are of one length.
  await paste(page, plate(20));
  await patient(parts(page)).toHaveCount(2);
  await expect(late).toContainText('pasted-2.svg was not opened');
  // Twice in a row, as by an impatient hand: the second is being opened.
  await paste(page, plate(30), plate(30));
  await patient(parts(page)).toHaveCount(3);
  await expect(late).toHaveCount(0);
});

test('the first SVG file box takes design.svg and Offcut SVG downloads with the quote open at 900 × 600', async ({ page, browserName }) => {
  await page.setViewportSize({ width: 900, height: 600 });
  await page.goto('/');
  await page.locator('input[type=file][accept*=".svg" i]').first().setInputFiles({
    name: 'design.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(design),
  });
  await expect(parts(page)).toHaveCount(4);
  await page.getByLabel('Time').fill('5');
  await page.getByText('Advanced', { exact: true }).click();
  await page.getByLabel('Workers').fill('1');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await page.getByLabel('Search progress').waitFor({ state: 'attached' });
  // Text that is no drawing is nobody's loss. Firefox empties a script-made paste.
  expect(await paste(page, { text: 'ordinary text' }, { text: design })).toEqual([false, browserName !== 'firefox']);
  await expect(page.getByRole('alert')).toHaveText(browserName === 'firefox' ? [] : [/^pasted-1\.svg was not opened, because Nestbolt was busy\./]);
  await expect(page.locator('.summary')).toContainText('4/4', { timeout: 90_000 });
  await expect(parts(page)).toHaveCount(4);
  await page.locator('.quote-report summary').click();
  await expect(page.getByLabel('Sheet cost', { exact: true })).toBeVisible();
  await expect(page.locator('.sheets svg.sheet').first()).toBeVisible();
  const offcut = page.getByRole('button', { name: 'Offcut SVG', exact: true }).first();
  await expect(offcut).toBeVisible();
  const [download] = await Promise.all([page.waitForEvent('download'), offcut.click()]);
  expect(download.suggestedFilename()).toMatch(/^sheet-0-offcut-\d+\.svg$/);
  expect(readFileSync(await download.path(), 'utf8')).toContain('id="SHEET"');
});
