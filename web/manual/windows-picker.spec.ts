// Run only on a dedicated Windows test desktop. Do not subscribe to
// 'filechooser' here. Let Edge open the real Windows Open dialog.
import { test, expect, type Browser, type Locator, type Page, type TestInfo } from '@playwright/test';
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { promisify } from 'node:util';
import { checkBatch, workshopDrawings } from '../tests/usb-job.js';

test.use({ channel: 'msedge', headless: false, offline: true, viewport: { width: 1440, height: 960 } });

async function trial(browser: Browser, page: Page, info: TestInfo, folder: boolean) {
  test.setTimeout(150_000);
  const app = process.env.NESTBOLT_PICKER_HTML ?? fileURLToPath(new URL('../../target/offline-app/nestbolt-app.html', import.meta.url));
  console.log('Offline HTML SHA-256', createHash('sha256').update(readFileSync(app)).digest('hex'));
  const helper = fileURLToPath(new URL('windows-picker.ps1', import.meta.url));
  const drawings = mkdtempSync(info.outputPath('Nestbolt drawings-'));
  const files = workshopDrawings(drawings);
  if (folder) {
    // A different part under the same name would replace the L if subfolders leaked in.
    mkdirSync(join(drawings, 'Backup'));
    copyFileSync(files[1], join(drawings, 'Backup', basename(files[0])));
    writeFileSync(join(drawings, 'order.csv'), 'filename,quantity\r\n' + files.map(f => basename(f) + ',1').join('\r\n'));
  }
  const session = await browser.newBrowserCDPSession();
  const { processInfo } = await session.send('SystemInfo.getProcessInfo');
  const pid = processInfo.find(p => p.type === 'browser')!.id;
  const external: string[] = [];
  page.on('request', r => { if (!/^(file|data|blob):/.test(r.url())) external.push(r.url()); });
  await page.goto(pathToFileURL(app).href);
  await expect(page.locator('.app header h1')).toHaveText('Nestbolt');
  if (folder) {
    page.on('pageerror', error => console.error('Folder page error', error.message));
    page.on('console', message => {
      if (message.text().startsWith('Folder input:')) console.log(message.text());
    });
    await page.evaluate(() => {
      for (const kind of ['change', 'cancel']) document.addEventListener(kind, event => {
        const input = event.target;
        if (input instanceof HTMLInputElement && input.webkitdirectory) {
          console.log('Folder input:', kind, input.files?.length, 'files.');
        }
      }, true);
    });
  }
  console.log(`Microsoft Edge ${browser.version()} opened the local HTML offline.`);
  const choose = page.getByRole('button', { name: folder ? 'Open DXF folder' : 'Choose files', exact: true });
  const button = folder || await choose.count() ? choose : page.locator('.drop input[type=file]'); // v0.6.0
  async function pick(control: Locator, directory: string, asFolder: boolean) {
    const args = ['-NoProfile', '-STA', '-File', helper, String(pid), directory];
    if (asFolder) args.push('-Folder');
    const [picker] = await Promise.all([
      promisify(execFile)('powershell.exe', args, { timeout: 50_000 }),
      control.click(),
    ]);
    console.log(picker.stdout.trim());
  }
  await pick(button, drawings, folder);
  if (folder) {
    const review = page.getByRole('dialog');
    await expect(review).toContainText(basename(drawings), { timeout: 15_000 });
    await expect(review).toContainText('24 of 24 selected');
    await expect(review).toContainText('Files in subfolders were skipped');
    await expect(review.getByRole('checkbox', { checked: true })).toHaveCount(24);
    const attach = review.getByRole('checkbox', { name: 'Review quantities from order.csv' });
    if (await attach.count()) await attach.check();
    else await review.getByLabel('Order to review').selectOption('order.csv'); // v0.6.1
    await review.getByRole('button', { name: 'Open 24 DXFs' }).click();
    await expect(review).toContainText('24 ordered', { timeout: 20_000 });
    await review.getByRole('button', { name: 'Apply order' }).click();
    await expect(page.locator('.order-start')).toContainText('24 ordered · 0 cut · 24 to cut');
    console.log('24 of 24 DXFs preselected. Nested duplicate skipped. Order CSV matched all 24 parts.');
  }
  const edited = await checkBatch(page);
  if (folder) await expect(page.locator('.order-status')).toContainText('Order matches');
  // This check can also be dispatched against older published downloads.
  const legacy = /^Nestbolt 0\.6\.[012],/.test(await page.locator('.offline').innerText());
  if (!legacy) {
    await page.getByRole('button', { name: 'NB-Test-01-1 #1', exact: true }).press('Escape');
    await expect(page.getByRole('button', { name: 'Zoom to part' })).toBeDisabled();
    const stock = page.locator('.sheet .stock');
    const width = (await stock.boundingBox())!.width;
    await stock.hover({ force: true });
    await page.mouse.wheel(0, -300);
    await expect.poll(async () => (await stock.boundingBox())!.width).toBeGreaterThan(width * 1.5);
    await page.getByRole('button', { name: 'Zoom in', exact: true }).click();
    const [again] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'DXF', exact: true }).click()]);
    expect(readFileSync(await again.path()).equals(readFileSync(await edited.path()))).toBe(true);
    await page.getByRole('button', { name: 'Fit sheet' }).click();
    expect((await stock.boundingBox())!.width).toBeCloseTo(width, 1);
    console.log('Wheel and button zoom without a selection. All 24 cuts exported byte for byte while zoomed. Fit restored the sheet.');
  }
  const check = page.getByRole('button', { name: 'Check sheet files', exact: true });
  if (folder && !legacy) {
    const output = mkdtempSync(info.outputPath('Nestbolt drawings-'));
    const name = edited.suggestedFilename();
    await edited.saveAs(join(output, name));
    mkdirSync(join(output, 'Backup'));
    copyFileSync(files[1], join(output, 'Backup', name));
    await check.click();
    const dialog = page.getByRole('dialog');
    await pick(dialog.getByRole('button', { name: 'Choose DXF folder' }), output, true);
    await expect(dialog).toContainText(basename(output), { timeout: 15_000 });
    await expect(dialog.getByRole('status')).toContainText('The DXF matches the current export', { timeout: 20_000 });
    console.log('Windows selected the exported DXF folder. The edited sheet matched and the stale backup was skipped.');
  }
  expect(external).toEqual([]);
  console.log('All 24 parts exported. The L moved and turned 90 degrees. The other 23 cuts stayed in place. No external requests.');
}

test('Windows Ctrl+A, move one L, rotate it and verify the exported cuts', async ({ browser, page }, info) => {
  await trial(browser, page, info, false);
});

test('Windows folder selection, skip the backup, apply the order and verify the cuts', async ({ browser, page }, info) => {
  await trial(browser, page, info, true);
});
