import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { init, memoryBytes, NestboltError } from 'nestbolt-wasm';

test('initialization shares its promise, rejects unsupported sources and permits retries', async () => {
  for (const source of [null, {}, 7, false, [42], Promise.resolve(17)]) {
    const pending = init(source);
    assert.equal(init(), pending);
    await assert.rejects(pending, error =>
      error instanceof NestboltError && error.code === 'invalid_argument' && error.field === 'source');
  }
  const pending = init(new Uint8Array([1, 2]));
  assert.throws(memoryBytes, { name: 'NestboltError', code: 'not_initialized', message: 'call init() first' });
  await assert.rejects(pending, error => error instanceof NestboltError && error.code === 'init' &&
    error.field === null && error.cause instanceof WebAssembly.CompileError);
  const success = init();
  assert.equal(init(), success);
  assert.equal(await success, undefined);
  assert.equal(init(), success);
  assert.ok(memoryBytes() > 0);
});

// A fresh module instance for each source ensures the cached initializer cannot hide a broken branch.
for (const expression of ['url', 'url.href', 'new Request(url)', 'fileURLToPath(url)', "'./engine/nestbolt_wasm_bg.wasm'",
  'arrayBuffer', 'bytes', 'view', 'await WebAssembly.compile(bytes)', 'response()', 'Promise.resolve(response())',
  'request', 'remote', 'remote.href']) {
  test(`initialize from ${expression}`, () => {
    const input = `
      import assert from 'node:assert/strict';
      import { readFile } from 'node:fs/promises';
      import { fileURLToPath } from 'node:url';
      import { init, memoryBytes } from 'nestbolt-wasm';
      const url = new URL(import.meta.resolve('nestbolt-wasm/nestbolt_wasm_bg.wasm'));
      const bytes = await readFile(url);
      const arrayBuffer = Uint8Array.from(bytes).buffer;
      const padded = Buffer.concat([Buffer.alloc(3), bytes, Buffer.alloc(5)]);
      const view = new DataView(padded.buffer, padded.byteOffset + 3, bytes.length);
      const remote = new URL('https://nestbolt.invalid/engine.wasm');
      const request = new Request(remote);
      const response = () => new Response(bytes, { headers: { 'content-type': 'application/wasm' } });
      globalThis.fetch = async source => {
        assert.equal(source instanceof Request ? source.url : String(source), remote.href);
        return response();
      };
      await init(${expression});
      assert.ok(memoryBytes() > 0);
    `;
    const run = spawnSync(process.execPath, ['--input-type=module'], {
      input, cwd: new URL('../', import.meta.url), encoding: 'utf8', windowsHide: true,
    });
    assert.equal(run.status, 0, run.error?.message || run.stderr);
  });
}
