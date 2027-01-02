import * as engine from './engine/nestbolt_wasm.js';

export class NestboltError extends Error {
  constructor(code, message, field = null, options) {
    super(message, options);
    this.name = 'NestboltError';
    this.code = code;
    this.field = field;
  }
}

function invalid(field, expected, options) {
  return new NestboltError('invalid_argument', `${field} must be ${expected}`, field, options);
}

function failure(code, cause) {
  if (cause instanceof WebAssembly.RuntimeError) code = 'trap';
  const message = cause instanceof Error ? cause.message : String(cause);
  return new NestboltError(code, message, null, { cause });
}

async function loadSource(source) {
  if (source instanceof Promise) {
    const response = await source;
    if (!(response instanceof Response)) throw invalid('source', 'a promise of a Response');
    return response;
  }
  if (globalThis.process?.versions?.node) {
    let file;
    if (source === undefined) file = new URL('./engine/nestbolt_wasm_bg.wasm', import.meta.url);
    else if (source instanceof URL && source.protocol === 'file:') file = source;
    else if (source instanceof Request && source.url.startsWith('file:')) file = new URL(source.url);
    else if (typeof source === 'string') {
      if (/^file:/i.test(source)) file = new URL(source);
      else if (/^[a-z]:/i.test(source) || !/^[a-z][a-z\d+.-]*:/i.test(source)) file = source;
    }
    if (file !== undefined) {
      const specifier = 'node:fs/promises';
      const { readFile } = await import(/* @vite-ignore */ /* webpackIgnore: true */ specifier);
      return readFile(file);
    }
  }
  if (ArrayBuffer.isView(source)) return new Uint8Array(source.buffer, source.byteOffset, source.byteLength);
  if (source === undefined || typeof source === 'string' || source instanceof URL ||
      source instanceof Request || source instanceof Response || source instanceof ArrayBuffer ||
      source instanceof WebAssembly.Module) return source;
  throw invalid('source', 'a URL, path, Request, Response, Promise<Response>, Wasm bytes or WebAssembly.Module');
}

let initialization;
let initialized = false;

export function init(source) {
  // Keep the actual promise so simultaneous callers share both success and failure.
  initialization ??= loadSource(source)
    .then(module_or_path => engine.default({ module_or_path }))
    .then(() => { initialized = true; })
    .catch(cause => {
      initialization = undefined;
      if (cause instanceof NestboltError) throw cause;
      throw failure('init', cause);
    });
  return initialization;
}

function operation(run) {
  return (...args) => {
    if (!initialized) throw new NestboltError('not_initialized', 'call init() first');
    try {
      return run(...args);
    } catch (cause) {
      if (cause instanceof NestboltError) throw cause;
      throw failure('engine', cause);
    }
  };
}

function plain(value) {
  return Object.prototype.toString.call(value) === '[object Object]';
}

function optionsObject(value) {
  if (value === undefined) return {};
  if (!plain(value)) throw invalid('options', 'a plain object');
  return value;
}

function stringify(value, field) {
  try {
    const json = JSON.stringify(value);
    if (typeof json === 'string') return json;
  } catch (cause) {
    throw invalid(field, 'JSON-serializable', { cause });
  }
  throw invalid(field, 'JSON-serializable');
}

function document(value, field) {
  if (typeof value === 'string') return value;
  if (!plain(value)) throw invalid(field, 'a plain object or JSON text');
  return stringify(value, field);
}

function namedOptions(value, field = 'options') {
  if (value === undefined) return '{}';
  const json = document(value, field);
  if (typeof value === 'string') {
    try {
      if (plain(JSON.parse(json))) return json;
    } catch (cause) {
      throw invalid(field, 'a JSON object', { cause });
    }
  } else if (json.startsWith('{')) {
    // A custom toJSON can turn even a plain object into a positional array.
    return json;
  }
  throw invalid(field, 'a JSON object');
}

function string(value, field) {
  if (typeof value !== 'string') throw invalid(field, 'a string');
  return value;
}

function boolean(value, field) {
  if (typeof value !== 'boolean') throw invalid(field, 'a boolean');
  return value;
}

function fileList(files) {
  if (!Array.isArray(files)) throw invalid('files', 'an array of drawings');
  const drawings = [];
  for (let i = 0; i < files.length; i++) {
    const file = files[i];
    if (!plain(file)) throw invalid(`files[${i}]`, 'an object with name and text');
    drawings.push({
      name: string(file.name, `files[${i}].name`),
      text: string(file.text, `files[${i}].text`),
    });
  }
  return JSON.stringify(drawings);
}

export const importFiles = operation((files, options) =>
  JSON.parse(engine.import_files_with_options(fileList(files), namedOptions(options))));

export const inspectFiles = operation((files, options) =>
  JSON.parse(engine.inspect_files(fileList(files), namedOptions(options))));

export const importSheet = operation((name, text, options) =>
  JSON.parse(engine.import_sheet(string(name, 'name'), string(text, 'text'), namedOptions(options))));

export const decodeDrawing = operation((name, bytes) => {
  if (bytes instanceof ArrayBuffer) bytes = new Uint8Array(bytes);
  if (!(bytes instanceof Uint8Array)) throw invalid('bytes', 'a Uint8Array or ArrayBuffer');
  return engine.decode_drawing(string(name, 'name'), bytes);
});

export const inspectJob = operation((job, units) =>
  JSON.parse(engine.inspect_job(document(job, 'job'), string(units, 'units'))));

export const estimateSheets = operation((library, request) =>
  JSON.parse(engine.estimate_sheets(document(library, 'library'), document(request, 'request'))));

function search({ seconds, seed = 0, repeatable = false, timeLimitSeconds, onProgress }, solve) {
  if (!Number.isFinite(seconds) || seconds <= 0) throw invalid('seconds', 'a finite number greater than zero');
  if (!Number.isSafeInteger(seed) || seed < 0 || seed > 0xffffffff) {
    throw invalid('seed', 'a safe integer in 0..4294967295');
  }
  boolean(repeatable, 'repeatable');
  if (timeLimitSeconds !== undefined) {
    if (!repeatable) throw invalid('timeLimitSeconds', 'used with repeatable: true');
    if (!Number.isFinite(timeLimitSeconds) || timeLimitSeconds < seconds || timeLimitSeconds > 3600) {
      throw invalid('timeLimitSeconds', 'a finite number between seconds and 3600');
    }
  }
  if (onProgress !== undefined && typeof onProgress !== 'function') throw invalid('onProgress', 'a function');
  let callbackError;
  function progress(elapsedSeconds, material, layout, stage) {
    // A stage says what happens after the search; the events are about the search.
    if (!onProgress || callbackError || stage !== undefined) return;
    try {
      const event = { elapsedSeconds, material };
      if (layout !== undefined) event.layout = JSON.parse(layout);
      onProgress(event);
    } catch (cause) {
      // The engine ignores callback exceptions and continues its synchronous search.
      callbackError = new NestboltError('callback', 'onProgress threw during the search', 'onProgress', { cause });
    }
  }
  const result = solve(seconds, seed, repeatable, progress, timeLimitSeconds);
  if (callbackError) throw callbackError;
  return JSON.parse(result);
}

export const nest = operation((library, request, options) => {
  const settings = optionsObject(options);
  const { liveIntervalSeconds = 0 } = settings;
  if (!Number.isFinite(liveIntervalSeconds) || liveIntervalSeconds < 0) {
    throw invalid('liveIntervalSeconds', 'a finite nonnegative number');
  }
  return search(settings, (seconds, seed, repeatable, progress, timeLimit) => engine.nest(
    document(library, 'library'), document(request, 'request'), seconds, seed, repeatable, liveIntervalSeconds,
    progress, undefined, timeLimit));
});

export const nestJob = operation((job, options) => search(optionsObject(options), (seconds, seed, repeatable, progress, timeLimit) =>
  engine.nest_job(document(job, 'job'), seconds, seed, repeatable, progress, timeLimit)));

function layoutDocuments(library, request, layout) {
  return [document(library, 'library'), document(request, 'request'), document(layout, 'layout')];
}

export const validate = operation((library, request, layout) =>
  JSON.parse(engine.validate(...layoutDocuments(library, request, layout))));

function sheetArguments(sheetId, options, prefix = '') {
  // The engine's own default (crates/core/src/project/lightburn.rs): the outline is on for lbrn2, off for SVG and DXF.
  const { format = 'svg', sheetOutline = format === 'lbrn2' } = options;
  return [string(sheetId, prefix + 'sheetId'), string(format, prefix + 'format'), boolean(sheetOutline, prefix + 'sheetOutline')];
}

export const exportSheet = operation((library, request, layout, sheetId, options) =>
  engine.export_sheet(...layoutDocuments(library, request, layout), ...sheetArguments(sheetId, optionsObject(options))));

export const exportSheets = operation((library, request, layout, files) => {
  if (!Array.isArray(files)) throw invalid('files', 'an array of sheet exports');
  const outputs = [];
  for (let i = 0; i < files.length; i++) {
    const file = files[i];
    if (!plain(file)) throw invalid(`files[${i}]`, 'an object with a sheetId');
    outputs.push(sheetArguments(file.sheetId, file, `files[${i}].`));
  }
  const checked = new engine.SheetExport(...layoutDocuments(library, request, layout));
  try {
    return outputs.map(args => checked.sheet(...args));
  } finally {
    checked.free();
  }
});

export const extractOffcuts = operation((library, request, layout, sheetId, options) =>
  JSON.parse(engine.extract_offcuts(...layoutDocuments(library, request, layout),
    string(sheetId ?? '', 'sheetId'), namedOptions(options))));

export const exportOffcut = operation((remnant, options) => {
  const { format = 'svg' } = optionsObject(options);
  return engine.export_offcut(document(remnant, 'remnant'), string(format, 'format'));
});

export const quoteLayout = operation((library, request, layout, pricing, since) =>
  JSON.parse(engine.quote_layout(...layoutDocuments(library, request, layout), namedOptions(pricing, 'pricing'),
    since == null ? undefined : document(since, 'since'))));

export const memoryBytes = operation(engine.memory_bytes);
