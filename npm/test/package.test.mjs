import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFile, mkdir, readFile, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import * as api from 'nestbolt-wasm';
import manifest from 'nestbolt-wasm/package.json' with { type: 'json' };
import * as raw from '../engine/nestbolt_wasm.js';
import { checkFiles } from '../scripts/prepack.mjs';
import { root, tempDirectory } from './fixtures.mjs';

const directory = join(root, 'npm');
const readme = await readFile(join(directory, 'README.md'), 'utf8');

test('private dependency-free package matches the workspace and its paired build', async () => {
  const cargo = await readFile(join(root, 'Cargo.toml'), 'utf8');
  const workspace = cargo.match(/^\[workspace\.package\]([^[]*)/m)[1];
  assert.equal(manifest.version, workspace.match(/^version\s*=\s*"([^"]+)"/m)[1]);
  assert.equal(manifest.private, true);
  assert.equal(manifest.dependencies, undefined);
  assert.equal(manifest.devDependencies, undefined);
  const lock = await readFile(join(root, 'Cargo.lock'), 'utf8');
  const version = lock.match(/^name = "wasm-bindgen"\r?\nversion = "([^"]+)"/m)[1];
  assert.equal(readme.match(/wasm-bindgen (\d+\.\d+\.\d+)/)[1], version);
  checkFiles(directory);
  const licences = {
    LICENSE: 'LICENSE', THIRD_PARTY_NOTICES: 'THIRD_PARTY_NOTICES', Sparrow_LICENSE: 'crates/core/Sparrow_LICENSE',
  };
  assert.deepEqual([...manifest.files].sort(), ['index.js', 'index.d.ts', 'engine/nestbolt_wasm.js',
    'engine/nestbolt_wasm_bg.wasm', ...Object.keys(licences)].sort());
  for (const [file, source] of Object.entries(licences)) {
    assert.deepEqual(await readFile(join(directory, file)), await readFile(join(root, source)));
  }
});

test('every generated operation has a public wrapper or an explicit legacy exemption', () => {
  const wrappers = {
    import_files_with_options: 'importFiles', inspect_files: 'inspectFiles', import_sheet: 'importSheet', name_files: 'nameFiles',
    decode_drawing: 'decodeDrawing', decode_list: 'decodeList', add_list: 'addList', inspect_job: 'inspectJob', estimate_sheets: 'estimateSheets',
    nest: 'nest', nest_job: 'nestJob', validate: 'validate', export_sheet: 'exportSheet',
    part_names: 'partNames', part_labels: 'partLabels', job_sheet: 'jobSheet', parts_csv: 'partsCsv',
    extract_offcuts: 'extractOffcuts', export_offcut: 'exportOffcut', quote_layout: 'quoteLayout', memory_bytes: 'memoryBytes',
  };
  // The browser app calls mirror_part; importFiles has the mirrored_copies option.
  const deliberatelyUnwrapped = ['import_files', 'mirror_part'];
  const operations = Object.keys(raw).filter(name => !['default', 'initSync'].includes(name));
  assert.deepEqual(operations.sort(), [...Object.keys(wrappers), ...deliberatelyUnwrapped].sort());
  assert.deepEqual(Object.keys(api).sort(), ['init', 'NestboltError', ...Object.values(wrappers)].sort());
  for (const name of Object.values(wrappers)) assert.equal(typeof api[name], 'function');
});

test('prepack names missing files and succeeds only with the complete manifest', async t => {
  const cwd = await tempDirectory(t);
  await writeFile(join(cwd, 'package.json'), JSON.stringify(manifest));
  await mkdir(join(cwd, 'scripts'));
  await copyFile(join(directory, 'scripts/prepack.mjs'), join(cwd, 'scripts/prepack.mjs'));
  const run = () => spawnSync(process.execPath, ['scripts/prepack.mjs'], { cwd, encoding: 'utf8', windowsHide: true });
  for (const file of manifest.files.filter(file => !file.startsWith('engine/'))) await writeFile(join(cwd, file), '');
  assert.throws(() => checkFiles(cwd), /engine\/nestbolt_wasm_bg\.wasm/);
  const missing = run();
  assert.equal(missing.status, 1, missing.error?.message);
  assert.match(missing.stderr, /run `python scripts\/build_web\.py --skip-bundle`/);
  assert.match(missing.stderr, /npm_package\.py --from/);
  for (const file of manifest.files.filter(file => file.startsWith('engine/'))) {
    await mkdir(dirname(join(cwd, file)), { recursive: true });
    await writeFile(join(cwd, file), '');
  }
  checkFiles(cwd);
  const complete = run();
  assert.equal(complete.status, 0, complete.error?.message || complete.stderr);
});

test('the README Node example runs verbatim with a package self-reference', () => {
  const match = readme.match(/<!-- example:node -->\s*```js\r?\n([\s\S]*?)\r?\n```\s*<!-- \/example:node -->/);
  assert.ok(match, 'missing marked Node example');
  const run = spawnSync(process.execPath, ['--input-type=module'], {
    input: match[1], cwd: directory, encoding: 'utf8', windowsHide: true,
  });
  assert.equal(run.status, 0, run.error?.message || run.stderr);
  assert.equal(run.stdout.trim(), 'valid=true, placed=2');
});
