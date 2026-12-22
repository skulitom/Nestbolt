import { expect, test } from '@playwright/test';
import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const directory = new URL('../../npm/', import.meta.url);
const assets = new Map([
  ['index.js', 'text/javascript'],
  ['engine/nestbolt_wasm.js', 'text/javascript'],
  ['engine/nestbolt_wasm_bg.wasm', 'application/wasm'],
]);

function example(readme: string, name: string): string {
  const markers = new RegExp('<!-- example:' + name + ' -->\\s*```js\\r?\\n([\\s\\S]*?)\\r?\\n```\\s*<!-- /example:' + name + ' -->');
  const match = markers.exec(readme);
  if (!match) throw new Error(`Missing ${name} example in npm/README.md`);
  return match[1];
}

test('the npm README module Worker nests every copy using the adjacent Wasm asset', async ({ page }) => {
  const missing = [...assets.keys()].filter(file => file.startsWith('engine/') && !existsSync(new URL(file, directory)));
  if (missing.length) {
    const reason = `Missing npm package files (${missing.join(', ')}). Run python scripts/build_web.py --skip-bundle first.`;
    if (process.env.CI !== undefined) throw new Error(reason);
    test.skip(true, reason);
  }

  const readme = readFileSync(new URL('README.md', directory), 'utf8');
  // A module Worker has no import map. Serve the README import at its native ESM URL.
  const worker = example(readme, 'worker').replace("'nestbolt-wasm'", "'/__npm__/index.js'");
  const pageScript = example(readme, 'page');
  await page.route('**/__npm__/**', route => {
    const file = new URL(route.request().url()).pathname.slice('/__npm__/'.length);
    if (file === '') return route.fulfill({
      contentType: 'text/html',
      body: `<!doctype html><output></output><script type="module">${pageScript}</script>`,
    });
    if (file === 'nest-worker.js') return route.fulfill({ contentType: 'text/javascript', body: worker });
    const contentType = assets.get(file);
    if (!contentType) return route.fulfill({ status: 404, body: 'Unknown package file' });
    return route.fulfill({ path: fileURLToPath(new URL(file, directory)), contentType });
  });

  await page.goto('/__npm__/');
  // The example may search for ten seconds, and a busy computer needs longer than the usual five to load and finish it.
  await expect(page.locator('output')).toHaveText('valid=true, placed=2/2', { timeout: 60_000 });
});
