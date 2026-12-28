// Run only on a dedicated Windows test desktop. Do not subscribe to
// 'filechooser' here. Let Edge open the real Windows Open dialog.
import { test, expect } from '@playwright/test';
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { promisify } from 'node:util';
import { checkBatch, workshopDrawings } from '../tests/usb-job.js';

test.use({ channel: 'msedge', headless: false, offline: true, viewport: { width: 1440, height: 960 } });

test('Windows Ctrl+A, move one L, rotate it and verify the exported cuts', async ({ browser, page }, info) => {
  test.setTimeout(150_000);
  const app = process.env.NESTBOLT_PICKER_HTML ?? fileURLToPath(new URL('../../target/offline-app/nestbolt-app.html', import.meta.url));
  console.log('Offline HTML SHA-256', createHash('sha256').update(readFileSync(app)).digest('hex'));
  const helper = fileURLToPath(new URL('windows-picker.ps1', import.meta.url));
  const drawings = info.outputPath('Nestbolt drawings');
  workshopDrawings(drawings);
  const session = await browser.newBrowserCDPSession();
  const { processInfo } = await session.send('SystemInfo.getProcessInfo');
  const pid = processInfo.find(p => p.type === 'browser')!.id;
  const external: string[] = [];
  page.on('request', r => { if (!/^(file|data|blob):/.test(r.url())) external.push(r.url()); });
  await page.goto(pathToFileURL(app).href);
  await expect(page.locator('.app header h1')).toHaveText('Nestbolt');
  console.log(`Microsoft Edge ${browser.version()} opened the local HTML offline.`);
  const choose = page.getByRole('button', { name: 'Choose files', exact: true });
  const button = await choose.count() ? choose : page.locator('.drop input[type=file]'); // v0.6.0
  const [picker] = await Promise.all([
    promisify(execFile)('powershell.exe', ['-NoProfile', '-STA', '-File', helper, String(pid), drawings], { timeout: 45_000 }),
    button.click(),
  ]);
  console.log(picker.stdout.trim());
  await checkBatch(page);
  expect(external).toEqual([]);
  console.log('All 24 parts exported. The L moved and turned 90 degrees. The other 23 cuts stayed in place. No external requests.');
});
