import { expect, test, type Page } from '@playwright/test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { nest } from './nest.js';
import { openDxfFolder } from './open-folder.js';

function plate(width = 60) {
  return ['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC',
    '0', 'SECTION', '2', 'ENTITIES', '0', 'LWPOLYLINE', '8', 'CUT', '90', '4', '70', '1',
    ...[[0, 0], [width, 0], [width, 40], [0, 40]].flatMap(([x, y]) => [10, x, 20, y]),
    '0', 'ENDSEC', '0', 'EOF', ''].join('\n');
}

const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true });
async function chooseFiles(page: Page, files: string | string[]) {
  const [picker] = await Promise.all([page.waitForEvent('filechooser'), button(page, 'Choose files').click()]);
  expect(picker.isMultiple()).toBe(true);
  await picker.setFiles(files);
}

test('a USB job picks only the DXFs in this folder, and an order only when selected', async ({ page }, info) => {
  const folder = info.outputPath('Workshop parts');
  mkdirSync(join(folder, 'Old versions'), { recursive: true });
  writeFileSync(join(folder, 'Old versions', 'A.dxf'), plate(400));
  writeFileSync(join(folder, 'A.dxf'), plate());
  writeFileSync(join(folder, 'Side 10.dxf'), plate(80));
  writeFileSync(join(folder, 'Side 2.DXF'), plate(70));
  writeFileSync(join(folder, '._A.dxf'), 'not a drawing');
  writeFileSync(join(folder, 'packing.svg'), 'not a drawing');
  writeFileSync(join(folder, 'order.csv'), 'A.dxf,2\nSide 2.DXF,4\nSide 10.dxf,1');
  writeFileSync(join(folder, 'draft.tsv'), 'not the order');
  await page.goto('/');
  await page.setViewportSize({ width: 390, height: 720 });
  await openDxfFolder(page, folder);
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('3 of 3 selected');
  await expect(dialog).toContainText('Files in subfolders were skipped');
  await expect(dialog.locator('.folder-left')).toHaveText(['packing.svg is an SVG drawing and is left out. Use Choose files to add it.']);
  await expect(dialog.getByRole('checkbox')).toHaveCount(3);
  await expect(dialog.locator('.folder-files span')).toHaveText(['A.dxf', 'Side 2.DXF', 'Side 10.dxf']);
  await expect(dialog.getByLabel('Order to review')).toHaveValue('');
  await button(page, 'Clear selection').click();
  await expect(button(page, 'Open 0 DXFs')).toBeDisabled();
  await button(page, 'Select all').click();
  await dialog.getByLabel('A.dxf').uncheck();
  await expect(button(page, 'Open 2 DXFs')).toBeEnabled();
  await dialog.getByLabel('A.dxf').check();
  await dialog.getByLabel('Order to review').selectOption('order.csv');
  await expect(button(page, 'Open 3 DXFs')).toBeInViewport();
  await button(page, 'Open 3 DXFs').click();
  await expect(dialog).toContainText('7 ordered');
  await button(page, 'Apply order').click();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(3);
  await expect(page.locator('table.parts')).toContainText('60 × 40 mm');
  await expect(page.locator('table.parts')).not.toContainText('400 × 40 mm');
  await expect(page.getByRole('alert')).toHaveCount(0);
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.getByLabel('Time').fill('2');
  await nest(page);
  await openDxfFolder(page, folder);
  await expect(dialog).toContainText('Reopening 3 drawings');
  await button(page, 'Cancel').click();
  await expect(page.locator('.summary')).toContainText('7/7');
  await expect(page.locator('.order-status')).toContainText('Order matches');
});

test('a folder of DXFs names the SVG drawings and LightBurn projects that stay out of the job', async ({ page }, info) => {
  const folder = info.outputPath('Mixed');
  mkdirSync(join(folder, 'Old'), { recursive: true });
  const svgs = Array.from({ length: 10 }, (_, i) => `logo ${i + 1}.${i ? 'svg' : 'SVG'}`);
  for (const name of [...svgs, 'sign.lbrn2', 'old sign.lbrn', '._ghost.svg', '._ghost.lbrn2', 'quote.pdf', 'photo.png', 'plate.bak', join('Old', 'nested.svg')]) writeFileSync(join(folder, name), 'x');
  await page.goto('/?lang=zh');
  const pick = async (name: string) => {
    const [picker] = await Promise.all([page.waitForEvent('filechooser'), button(page, name).click()]);
    // Firefox can tell of the files after the app has read them, as in open-folder.ts.
    await picker.setFiles(folder, { timeout: 10_000 }).catch(() => {});
  };
  const dialog = page.getByRole('dialog');
  const out = dialog.locator('.folder-left');
  await pick('打开 DXF 文件夹');
  await expect(out).toHaveText([/^未包含 SVG 图纸：logo 1\.SVG, .*logo 8\.svg，另有 2 个。/, /^未包含 LightBurn 项目：old sign\.lbrn, sign\.lbrn2。/]);
  await page.goto('/');
  await openDxfFolder(page, folder);
  await expect(dialog).toContainText('No DXF files in this folder.');
  const said = [`${svgs.slice(0, 8).join(', ')} and 2 more are SVG drawings and are left out. Use Choose files to add them.`,
    'old sign.lbrn, sign.lbrn2 are LightBurn projects and are left out. A LightBurn project replaces the open job, so open it by itself with Choose files.'];
  await expect(out).toHaveText(said);
  await button(page, 'Cancel').click();
  writeFileSync(join(folder, 'plate.dxf'), plate());
  await page.setViewportSize({ width: 390, height: 568 });
  await openDxfFolder(page, folder);
  await expect(out).toHaveText(said);
  await expect(dialog.getByRole('checkbox')).toHaveCount(1);
  for (const name of ['ghost', 'nested', 'quote', 'photo', 'plate.bak']) await expect(dialog).not.toContainText(name);
  await button(page, 'Open 1 DXF').click();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('Choose files opens several drawings, and an empty DXF selection keeps the job', async ({ page }, info) => {
  const folder = info.outputPath('USB');
  const sub = join(folder, 'Parts');
  mkdirSync(sub, { recursive: true });
  const names = ['A.dxf', 'B.dxf'].map((name) => join(sub, name));
  for (const path of names) writeFileSync(path, plate());
  writeFileSync(join(folder, 'note.txt'), 'files for a job');
  await page.goto('/');
  await chooseFiles(page, names);
  const rows = page.locator('table.parts tbody tr');
  await expect(rows).toHaveCount(2);
  await openDxfFolder(page, folder);
  await expect(page.getByRole('dialog')).toContainText('No DXF files');
  await page.keyboard.press('Escape');
  await expect(rows).toHaveCount(2);
  await openDxfFolder(page, sub);
  await page.getByRole('dialog').getByLabel('B.dxf').uncheck();
  await button(page, 'Open 1 DXF').click();
  await expect(rows).toHaveCount(2);
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('a single order is visible before the drawings and is only read on request', async ({ page }, info) => {
  const folder = info.outputPath('Job');
  mkdirSync(join(folder, 'Backup'), { recursive: true });
  writeFileSync(join(folder, 'Backup', 'old.csv'), 'Plate,77');
  writeFileSync(join(folder, '._order.tsv'), 'Plate,99');
  writeFileSync(join(folder, 'week 2.TSV'), 'Plate\t6');
  writeFileSync(join(folder, 'Plate.dxf'), plate());
  await page.goto('/');
  await page.setViewportSize({ width: 390, height: 568 });
  await page.evaluate(() => {
    const read = File.prototype.arrayBuffer;
    File.prototype.arrayBuffer = function () {
      if (/\.(csv|tsv)$/i.test(this.name)) document.documentElement.dataset.orderRead = this.name;
      return read.call(this);
    };
  });
  const dialog = page.getByRole('dialog');
  const attach = dialog.getByRole('checkbox', { name: 'Review quantities from week 2.TSV' });
  await openDxfFolder(page, folder);
  await expect(attach).toBeInViewport();
  await expect(attach).not.toBeChecked();
  await expect(dialog).toContainText('Drawings only');
  await attach.check();
  await expect(dialog).toContainText('Next, review week 2.TSV');
  await attach.uncheck();
  await button(page, 'Open 1 DXF').click();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await expect(page.locator('html')).not.toHaveAttribute('data-order-read');
  await expect(dialog).toHaveCount(0);
  await openDxfFolder(page, folder);
  await expect(attach).not.toBeChecked();
  await attach.check();
  await expect(page.locator('html')).not.toHaveAttribute('data-order-read');
  await button(page, 'Open 1 DXF').click();
  await expect(dialog).toContainText('6 ordered');
  await expect(page.locator('html')).toHaveAttribute('data-order-read', 'week 2.TSV');
  await button(page, 'Apply order').click();
  await expect(page.locator('.order-start')).toContainText('6 ordered');
});

test('a pending spreadsheet and a folder file with the same name remain distinct', async ({ page }, info) => {
  const folder = info.outputPath('Job');
  mkdirSync(folder, { recursive: true });
  const pending = info.outputPath('order.csv');
  writeFileSync(pending, 'Plate,3');
  writeFileSync(join(folder, 'order.csv'), 'Plate,8');
  writeFileSync(join(folder, 'Plate.dxf'), plate());
  await page.goto('/');
  for (const replace of [false, true]) {
    await chooseFiles(page, pending);
    await expect(page.locator('.order-start')).toContainText('Add the drawings');
    await openDxfFolder(page, folder);
    const dialog = page.getByRole('dialog');
    const list = dialog.getByLabel('Order to review');
    await expect(list.locator('option')).toHaveText(['Keep pending order · order.csv', 'From this folder · order.csv']);
    await expect(list).toHaveValue('');
    if (replace) await list.selectOption('order.csv');
    await button(page, 'Open 1 DXF').click();
    await expect(dialog).toContainText(replace ? '8 ordered' : '3 ordered');
    await button(page, 'Apply order').click();
    await button(page, 'New').click();
  }
});
