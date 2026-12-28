// Opt-in, on an isolated Windows desktop. Unlike Playwright's filechooser
// helper this leaves the Windows Open dialog in charge of selecting files.
import { chromium, expect } from '@playwright/test';
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { promisify } from 'node:util';

if (process.platform !== 'win32' || !process.argv[2]) {
  throw new Error('On a dedicated Windows test desktop run node web/tests/windows-picker.mjs path/to/nestbolt-app.html');
}
const app = resolve(process.argv[2]);
console.log('Offline HTML SHA-256', createHash('sha256').update(readFileSync(app)).digest('hex'));
const helper = fileURLToPath(new URL('windows-picker.ps1', import.meta.url));
const names = Array.from({ length: 24 }, (_, i) => `NB-Test-${String(i + 1).padStart(2, '0')}`);
const drawings = mkdtempSync(join(tmpdir(), 'Nestbolt drawings '));
let browser;
try {
  for (const [i, name] of names.entries()) {
    const width = 32 + i;
    writeFileSync(join(drawings, name + '.dxf'), [
      0, 'SECTION', 2, 'HEADER', 9, '$ACADVER', 1, 'AC1021', 9, '$INSUNITS', 70, 4, 0, 'ENDSEC',
      0, 'SECTION', 2, 'ENTITIES', 0, 'LWPOLYLINE', 100, 'AcDbEntity', 8, 'CUT', 100, 'AcDbPolyline', 90, 4, 70, 1,
      10, 0, 20, 0, 10, width, 20, 0, 10, width, 20, 20, 10, 0, 20, 20, 0, 'ENDSEC', 0, 'EOF', '',
    ].join('\r\n'));
  }
  browser = await chromium.launch({ channel: 'msedge', headless: false });
  const session = await browser.newBrowserCDPSession();
  const { processInfo } = await session.send('SystemInfo.getProcessInfo');
  const pid = processInfo.find(p => p.type === 'browser').id;
  const page = await browser.newPage({ offline: true });
  const external = [];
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
  const fields = page.locator('table.parts input[aria-label^="Quantity of "]');
  await expect(fields).toHaveCount(24, { timeout: 20_000 });
  const labels = await fields.evaluateAll(inputs => inputs.map(input => input.getAttribute('aria-label')));
  expect(labels.sort()).toEqual(names.map(name => `Quantity of ${name}-1`));
  expect(external).toEqual([]);
  console.log('Passed. All 24 drawings selected in Windows arrived as 24 separate parts. No external requests.');
} finally {
  await browser?.close();
  rmSync(drawings, { recursive: true, force: true, maxRetries: 3 });
}
