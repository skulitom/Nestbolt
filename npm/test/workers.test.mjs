import test from 'node:test';
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { isMainThread, parentPort, Worker, workerData } from 'node:worker_threads';
import { init, memoryBytes, nest, NestboltError } from 'nestbolt-wasm';
import { search, smallJob } from './fixtures.mjs';

async function readyWorker(t, seconds, cancel = false) {
  const worker = new Worker(new URL(import.meta.url), { workerData: { seconds, cancel } });
  t.after(() => worker.terminate());
  const [message] = await once(worker, 'message');
  assert.equal(message, 'ready');
  return worker;
}

function start(worker) {
  const reply = once(worker, 'message').then(([message]) => message);
  worker.postMessage('start');
  return reply;
}

if (!isMainThread) {
  assert.throws(memoryBytes, error => error instanceof NestboltError && error.code === 'not_initialized' &&
    error.field === null && error.message === 'call init() first');
  await init();
  const { library, request } = smallJob();
  parentPort.postMessage('ready');
  await once(parentPort, 'message');
  let started = false;
  const result = nest(library, request, {
    ...search, seconds: workerData.seconds,
    onProgress() {
      if (workerData.cancel && !started) {
        started = true;
        parentPort.postMessage('searching');
      }
    },
  });
  parentPort.postMessage({ valid: result.validation.valid, repeatable: result.repeatable, layout: JSON.stringify(result.layout) });
} else {
  test('two independently initialized Workers nest concurrently and replay the main layout byte for byte', async t => {
    await init();
    const { library, request } = smallJob();
    const main = nest(library, request, search);
    assert.equal(main.validation.valid, true);
    const workers = await Promise.all([readyWorker(t, 1), readyWorker(t, 1)]);
    const replies = await Promise.all(workers.map(start));
    for (const reply of replies) {
      assert.equal(reply.valid, true);
      // Same layout only when both runs finished their work before the real-time deadline (see the README).
      if (main.repeatable && reply.repeatable) assert.equal(reply.layout, JSON.stringify(main.layout));
      else t.diagnostic(`layout not compared: repeatable ${main.repeatable} and ${reply.repeatable} on this computer`);
    }
  });

  test('terminate a Worker during a 2 s search and solve the same job in a fresh Worker', async t => {
    const worker = await readyWorker(t, 2, true);
    const messages = [];
    worker.on('message', message => messages.push(message));
    assert.equal(await start(worker), 'searching');
    assert.equal(await worker.terminate(), 1);
    assert.deepEqual(messages, ['searching']);
    const replacement = await start(await readyWorker(t, 1));
    assert.equal(replacement.valid, true);
    assert.equal(JSON.parse(replacement.layout).placements.length, 2);
  });
}
