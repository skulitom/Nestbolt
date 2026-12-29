import test, { before, mock } from 'node:test';
import assert from 'node:assert/strict';
import * as api from 'nestbolt-wasm';
import * as raw from '../engine/nestbolt_wasm.js';
import { example, files, search, smallJob } from './fixtures.mjs';

let library, request, job, rawCalls = 0;
let memoryRead;
before(async () => {
  // Count calls at the Wasm boundary while forwarding them to the real instance.
  const instantiate = WebAssembly.instantiate;
  const tracker = mock.method(WebAssembly, 'instantiate', async (...args) => {
    const loaded = await instantiate(...args);
    const exports = { ...loaded.instance.exports };
    for (const name of [...Object.keys(raw), 'sheetexport_new']) {
      if (!Object.hasOwn(exports, name)) continue;
      const original = exports[name];
      exports[name] = (...values) => { rawCalls++; return original(...values); };
    }
    memoryRead = mock.method(exports, 'memory_bytes');
    return { ...loaded, instance: { exports } };
  });
  try {
    await api.init();
  } finally {
    tracker.mock.restore();
  }
  ({ library, request } = smallJob());
  job = await example('validation-job.json');
});

function boundaryError(error, code, field) {
  assert.ok(error instanceof api.NestboltError);
  assert.equal(error.name, 'NestboltError');
  assert.equal(error.code, code);
  assert.equal(error.field, field);
  return true;
}

function rejected(field, call) {
  const before = rawCalls;
  assert.throws(call, error => boundaryError(error, 'invalid_argument', field));
  assert.equal(rawCalls, before, `invalid ${field} reached the engine`);
  assert.equal(api.estimateSheets(library, request).sheets_lower_bound, 1);
}

test('document arguments reject non-objects before calling Wasm (TL1)', () => {
  for (const bad of [3, null, undefined, [], true, () => {}, new Map(), new Uint8Array()]) {
    rejected('library', () => api.nest(bad, request, search));
    rejected('request', () => api.nest(library, bad, search));
    rejected('layout', () => api.validate(library, request, bad));
    rejected('job', () => api.nestJob(bad, search));
    rejected('remnant', () => api.exportOffcut(bad));
  }
  const circular = {};
  circular.self = circular;
  rejected('request', () => api.estimateSheets(library, circular));
  rejected('request', () => api.estimateSheets(library, { quantity: 1n }));
  rejected('library', () => api.estimateSheets({ toJSON: () => undefined }, request));
});

test('batch export checks even the last file before preparing a layout', () => {
  const write = files => api.exportSheets(library, request, {}, files);
  const svg = { sheetId: 'sheet-0' };
  rejected('files', () => write(null));
  rejected('files[1]', () => write([svg, 'sheet-1']));
  rejected('files[1].sheetId', () => write([svg, {}]));
  rejected('files[1].format', () => write([svg, { ...svg, format: 3 }]));
  rejected('files[1].sheetOutline', () => write([svg, { ...svg, sheetOutline: 'yes' }]));
});

test('only named options and pricing reach the importer and quote engine (B4)', () => {
  for (const bad of [[25], '[25]', 25, null, 'null', '{', { toJSON: () => [25] }]) {
    rejected('pricing', () => api.quoteLayout(library, request, {}, bad));
    rejected('options', () => api.importFiles(files, bad));
    rejected('options', () => api.inspectFiles(files, bad));
    rejected('options', () => api.importSheet('sheet.svg', files[0].text, bad));
    rejected('options', () => api.extractOffcuts(library, request, {}, null, bad));
  }
  for (const bad of [[], null, 'svg']) {
    rejected('options', () => api.nest(library, request, bad));
    rejected('options', () => api.nestJob(job, bad));
    rejected('options', () => api.exportOffcut({}, bad));
    rejected('options', () => api.exportSheet(library, request, {}, 'sheet', bad));
  }
});

test('both search functions reject invalid seeds, budgets, flags and progress handlers (B1/B2/B6/B8)', () => {
  for (const run of [options => api.nest(library, request, options), options => api.nestJob(job, options)]) {
    for (const seed of [4294967296, -1, 1.5, NaN, '1', 1n]) {
      rejected('seed', () => run({ ...search, seed }));
      assert.throws(() => run({ ...search, seed }), /safe integer in 0\.\.4294967295/);
    }
    for (const seconds of [0, -1, NaN, Infinity, '1', undefined]) {
      rejected('seconds', () => run({ ...search, seconds }));
    }
    rejected('seconds', () => run());
    rejected('repeatable', () => run({ ...search, repeatable: 'true' }));
    for (const timeLimitSeconds of [0.9, 3601, NaN, Infinity, '5', null]) {
      rejected('timeLimitSeconds', () => run({ seconds: 1, repeatable: true, timeLimitSeconds }));
    }
    rejected('timeLimitSeconds', () => run({ seconds: 1, timeLimitSeconds: 5 }));
    for (const onProgress of [17, 'x', {}, null]) rejected('onProgress', () => run({ ...search, onProgress }));
  }
  for (const liveIntervalSeconds of [-1, NaN, Infinity, '1']) {
    rejected('liveIntervalSeconds', () => api.nest(library, request, { ...search, liveIntervalSeconds }));
  }
  for (const sheetOutline of ['true', 1]) {
    rejected('sheetOutline', () => api.exportSheet(library, request, {}, 'sheet', { sheetOutline }));
  }
});

test('drawings, file entries and positional strings are checked (B3)', () => {
  for (const bytes of ['<svg/>', [60, 115], new Uint16Array(2)]) {
    rejected('bytes', () => api.decodeDrawing('parts.svg', bytes));
  }
  for (const run of [api.importFiles, api.inspectFiles]) {
    rejected('files', () => run({}));
    rejected('files[1].text', () => run([files[0], { name: 'missing.svg' }]));
    rejected('files[0].name', () => run([{ text: '' }]));
    rejected('files[0]', () => run([null]));
  }
  rejected('name', () => api.decodeDrawing(null, new Uint8Array()));
  rejected('name', () => api.importSheet(2, ''));
  rejected('text', () => api.importSheet('sheet.svg', false));
  rejected('units', () => api.inspectJob({}, 1));
  rejected('sheetId', () => api.exportSheet(library, request, {}, null));
  rejected('sheetId', () => api.extractOffcuts(library, request, {}, 4));
  rejected('format', () => api.exportOffcut({}, { format: true }));
  rejected('format', () => api.exportSheet(library, request, {}, 'sheet', { format: 0 }));
});

test('engine diagnostics retain their exact original text', () => {
  for (const input of ['{bad JSON', JSON.stringify({ ...request, parts: [{ id: 'stale-id' }] })]) {
    let original;
    assert.throws(() => raw.estimate_sheets(JSON.stringify(library), input), error => {
      original = error;
      return typeof error === 'string';
    });
    assert.throws(() => api.estimateSheets(library, input), error => {
      boundaryError(error, 'engine', null);
      assert.equal(error.message, original);
      return true;
    });
    assert.equal(api.estimateSheets(library, request).sheets_lower_bound, 1);
  }
});

test('placement_anchor reaches the engine as supplied', () => {
  const extended = Object.freeze({ ...request, placement_anchor: 'bottom-left' });
  const expected = raw.estimate_sheets(JSON.stringify(library), JSON.stringify(extended));
  assert.deepEqual(api.estimateSheets(library, extended), JSON.parse(expected));
});

test('throwing progress handlers stop receiving events and retain the original cause', () => {
  const cause = new Error('handler failed');
  for (const run of [options => api.nest(library, request, options), options => api.nestJob(job, options)]) {
    let calls = 0;
    assert.throws(() => run({ ...search, onProgress() { calls++; throw cause; } }), error => {
      boundaryError(error, 'callback', 'onProgress');
      return error.cause === cause;
    });
    assert.equal(calls, 1);
    assert.equal(api.estimateSheets(library, request).sheets_lower_bound, 1);
  }
});

test('a Wasm trap retains its cause', () => {
  const cause = new WebAssembly.RuntimeError('test trap');
  memoryRead.mock.mockImplementationOnce(() => { throw cause; });
  assert.throws(api.memoryBytes, error => {
    boundaryError(error, 'trap', null);
    return error.cause === cause && error.message === cause.message;
  });
});
