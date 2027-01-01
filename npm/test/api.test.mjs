import test, { before } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { access, constants, stat, writeFile } from 'node:fs/promises';
import { delimiter, join } from 'node:path';
import {
  init, importFiles, inspectFiles, importSheet, decodeDrawing, inspectJob, estimateSheets,
  nest, nestJob, validate, exportSheet, exportSheets, extractOffcuts, exportOffcut, quoteLayout, memoryBytes,
} from 'nestbolt-wasm';
import { example, files, root, search, smallJob, svg, tempDirectory } from './fixtures.mjs';

let library, request, result, layout, sheetId;
const events = [];
before(async () => {
  await init();
  ({ library, request } = smallJob());
  result = nest(library, request, { ...search, liveIntervalSeconds: 0.1, onProgress: event => events.push(event) });
  layout = result.layout;
  sheetId = layout.sheets[0].id;
});

test('drawing bytes, import options and file inspection use the same drawing', () => {
  const bytes = new TextEncoder().encode(files[0].text);
  for (const input of [bytes, bytes.buffer, Buffer.from(bytes)]) {
    assert.equal(decodeDrawing(files[0].name, input), files[0].text);
  }
  assert.equal(library.parts.length, 2);
  const unsized = [{ name: 'units.svg', text: '<svg><rect width="60" height="30"/></svg>' }];
  const options = { tolerance: 0.05, svg_user_unit: 2 };
  const scaled = importFiles(unsized, options);
  assert.equal(scaled.tolerance, 0.05);
  assert.equal(scaled.parts[0].area_mm2, 120 * 60);
  assert.deepEqual(importFiles(unsized, JSON.stringify(options)), scaled);
  assert.deepEqual(inspectFiles(files), library.imports);
  assert.deepEqual(inspectFiles(files, '{}'), library.imports);
});

test('sheet import preserves the six-vertex L-shaped outline', () => {
  const text = svg('<path d="M0 0 H300 V80 H140 V200 H0 Z"/>');
  const imported = importSheet('offcut.svg', text, { tolerance: 0.01 });
  const [outline] = imported.outlines;
  assert.equal(imported.imports[0].file, 'offcut.svg');
  assert.equal(outline.width_mm, 300);
  assert.equal(outline.height_mm, 200);
  assert.equal(outline.outline_mm[0].outer.length, 6);
  assert.equal(outline.tolerance_mm, 0);
  const curved = importSheet('round.svg', svg('<circle cx="50" cy="50" r="25"/>'), '{"tolerance":0.01}');
  assert.equal(curved.outlines[0].tolerance_mm, 0.01);
});

test('inspection accepts the upstream job, estimate uses the imported part areas', async () => {
  const inspection = inspectJob(await example('sheet-job.json'), 'mm');
  assert.equal(inspection.units, 'mm');
  assert.equal(inspection.part_types, 2);
  assert.equal(inspection.total_parts, 6);
  assert.equal(inspection.available_sheets, 2);
  const estimate = estimateSheets(library, request);
  assert.equal(estimate.sheets_lower_bound, 1);
  assert.ok(Math.abs(estimate.net_part_area_mm2 - (60 * 30 + Math.PI * 25 ** 2)) < 1);
  assert.equal(memoryBytes() % 65536, 0);
  assert.ok(memoryBytes() > 0);
});

test('repeatable nest places each copy, reports previews and replays the same layout', t => {
  assert.equal(result.validation.valid, true);
  assert.equal(result.validation.metrics.placed_parts, 2);
  assert.deepEqual(layout.placements.map(p => [p.part_id, p.copy_index]).sort(),
    request.parts.map(p => [p.id, 0]).sort());
  assert.equal(typeof result.repeatable, 'boolean');
  assert.equal(result.seed, 1);
  assert.equal(result.seconds, search.seconds);
  assert.equal(typeof result.elapsed_seconds, 'number');
  assert.equal(result.parts_in_holes, 0);
  assert.equal(result.common_line, null);
  assert.equal(result.lead_in, null);
  assert.ok(events.some(event => Array.isArray(event.layout?.placements)));
  for (const event of events) {
    assert.equal(typeof event.elapsedSeconds, 'number');
    assert.equal(typeof event.material, 'number');
  }
  const replayEvents = [];
  const replay = nest(JSON.stringify(library), JSON.stringify(request), { ...search, onProgress: event => replayEvents.push(event) });
  assert.ok(replayEvents.length > 0);
  assert.ok(replayEvents.every(event => !('layout' in event)));
  assert.equal(replay.validation.valid, true);
  // The promise is conditional: the same layout only when both runs finished their work before the real-time
  // deadline. A slower computer (a CI runner) can report repeatable: false, and then nothing is promised.
  if (result.repeatable && replay.repeatable) assert.deepEqual(replay.layout, layout);
  else t.diagnostic(`replay not compared: repeatable ${result.repeatable} and ${replay.repeatable} on this computer`);
});

test('polygon jobs report a near miss with the input width and the width after both edge allowances', async () => {
  const job = await example('edge-fit-job.json');
  const outer = job.parts[0].geometry[0].outer;
  outer[1][0] = outer[2][0] = 1479.991;
  assert.throws(() => nestJob(job, { seconds: 1 }), error => {
    assert.match(error.message, /part panel does not fit any sheet/);
    assert.ok(error.message.includes('1479.991 × 1720.0 mm'));
    assert.ok(error.message.includes('1479.99 × 2979.99 mm'));
    return true;
  });
});

test('more real time preserves the work budget and the checked layout for both searches', async () => {
  const job = await example('edge-fit-job.json');
  for (const solve of [
    options => nest(library, { ...request, quick_start: true }, options),
    options => nestJob(job, options),
  ]) {
    const run = timeLimitSeconds => solve({ seconds: 0.1, seed: 1, repeatable: true, timeLimitSeconds });
    const first = run(30);
    const second = run(60);
    for (const result of [first, second]) {
      assert.equal(result.validation.valid, true);
      assert.equal(result.layout.placements.length, 2);
      assert.equal(result.repeatable, true);
      assert.equal(result.seconds, 0.1);
    }
    assert.deepEqual(first.layout, second.layout);
  }
});

test('keep leaves chosen placements where they are and nests the other copies around them', () => {
  const kept = { ...layout, placements: layout.placements.slice(0, 1) };
  const more = { ...request, parts: request.parts.map(part => ({ ...part, quantity: 2 })), keep: kept };
  const found = nest(library, more, search);
  assert.equal(found.validation.valid, true);
  assert.equal(found.validation.metrics.placed_parts, 4);
  const [wanted] = kept.placements;
  const same = found.layout.placements.find(p => p.part_id === wanted.part_id && p.copy_index === wanted.copy_index);
  assert.equal(same.sheet_id, wanted.sheet_id);
  assert.equal(same.transform.mirrored, wanted.transform.mirrored);
  // Reading a coordinate from JSON can change its last binary digit.
  for (const [a, b] of [[same.transform.translation[0], wanted.transform.translation[0]],
    [same.transform.translation[1], wanted.transform.translation[1]],
    [same.transform.rotation_radians, wanted.transform.rotation_radians]]) assert.ok(Math.abs(a - b) < 1e-9);
  assert.equal(validate(library, more, found.layout).valid, true);
  // Kept placements that overlap are refused with the reason.
  const stacked = { ...layout, placements: layout.placements.map(p => ({ ...p, transform: layout.placements[0].transform })) };
  assert.throws(() => nest(library, { ...request, keep: stacked }, search), /keep is not a valid layout for this request/);
});

test('nestJob accepts the validator polygon job and reports progress without a preview', async () => {
  const progress = [];
  const job = await example('validation-job.json');
  const result = nestJob(job, { ...search, onProgress: event => progress.push(event) });
  assert.equal(result.validation.valid, true);
  assert.equal(result.layout.placements.length, 4);
  assert.ok(progress.length > 0);
  assert.deepEqual(Object.keys(progress[0]).sort(), ['elapsedSeconds', 'material']);
  assert.equal(typeof result.stats, 'object');
});

test('validate returns violations for an off-sheet placement', () => {
  assert.deepEqual(validate(library, request, layout), result.validation);
  const moved = structuredClone(layout);
  moved.placements[0].transform.translation = [-1000, -1000];
  const report = validate(library, request, moved);
  assert.equal(report.valid, false);
  assert.ok(report.violations.length > 0);
  assert.equal(report.metrics, null);
});

test('SVG and DXF exports honor the outline flag', () => {
  for (const [format, header, outline] of [
    ['svg', /<svg\b/, /id="SHEET"/],
    ['dxf', /\bENTITIES\b/, /\n8\nSHEET\n/],
  ]) {
    const without = exportSheet(library, request, layout, sheetId, { format, sheetOutline: false });
    const withOutline = exportSheet(library, request, layout, sheetId, { format, sheetOutline: true });
    assert.match(without, header);
    assert.doesNotMatch(without, outline);
    assert.match(withOutline, outline);
    if (format === 'svg') assert.equal(exportSheet(library, request, layout, sheetId), without);
  }
});

test('exportSheets keeps file order and rejects the whole batch if the layout or a sheet is wrong', () => {
  const outputs = [{ sheetId, format: 'dxf' }, { sheetId }, { sheetId, format: 'dxf', sheetOutline: true }];
  const expected = outputs.map(file => exportSheet(library, request, layout, file.sheetId, file));
  assert.deepEqual(exportSheets(library, request, JSON.stringify(layout), outputs), expected);
  const invalid = structuredClone(layout);
  invalid.placements[0].transform.translation = [-1000, -1000];
  assert.throws(() => exportSheets(library, request, invalid, outputs),
    { name: 'NestboltError', code: 'engine', message: /independent validation/ });
  assert.throws(() => exportSheets(library, request, layout, [...outputs, { sheetId: 'absent' }]),
    { name: 'NestboltError', code: 'engine' });
  assert.deepEqual(exportSheets(library, request, layout, outputs), expected);
});

test('lbrn2 export keeps the engine default: the stock outline is on unless sheetOutline is false', () => {
  // An authored MIT fixture: one 20 x 10 mm cut rectangle in a minimal LightBurn project.
  const text = '<?xml version="1.0" encoding="UTF-8"?>\n<LightBurnProject FormatVersion="1">\n' +
    '  <CutSetting type="Cut"><index Value="0"/><doOutput Value="1"/></CutSetting>\n' +
    '  <Shape Type="Rect" CutIndex="0" W="20" H="10"><XForm>1 0 0 1 10 5</XForm></Shape>\n</LightBurnProject>\n';
  const project = importFiles([{ name: 'tag.lbrn2', text }]);
  const job = { parts: [{ id: project.parts[0].id, quantity: 2 }], sheets: [{ width_mm: 200, height_mm: 150, count: 1 }] };
  const nested = nest(project, job, search);
  const sheet = nested.layout.sheets[0].id;
  const outline = 'CutIndex="30" W="200" H="150"'; // the T1 sheet rectangle the LightBurn writer adds
  assert.ok(exportSheet(project, job, nested.layout, sheet, { format: 'lbrn2' }).includes(outline));
  assert.ok(exportSheet(project, job, nested.layout, sheet, { format: 'lbrn2', sheetOutline: true }).includes(outline));
  assert.ok(!exportSheet(project, job, nested.layout, sheet, { format: 'lbrn2', sheetOutline: false }).includes(outline));
  const [withStock, withoutStock] = exportSheets(project, job, nested.layout, [
    { sheetId: sheet, format: 'lbrn2' }, { sheetId: sheet, format: 'lbrn2', sheetOutline: false },
  ]);
  assert.ok(withStock.includes(outline));
  assert.ok(!withoutStock.includes(outline));
});

test('a budget above the engine limit of 300 s is refused by the engine', () => {
  assert.throws(() => nest(library, request, { ...search, seconds: 301 }),
    { name: 'NestboltError', code: 'engine', field: null, message: /300/ });
});

test('offcut reports select all sheets or one and export a reusable remnant', () => {
  const all = extractOffcuts(library, request, layout);
  assert.ok(all.total_area_mm2 > 0);
  assert.deepEqual(extractOffcuts(library, request, layout, null), all);
  assert.deepEqual(extractOffcuts(library, request, layout, sheetId, { mode: 'rectangular' }), all);
  const exact = extractOffcuts(library, request, layout, undefined, '{"mode":"exact"}');
  assert.equal(exact.mode, 'exact');
  const remnant = all.remnants[0];
  assert.equal(remnant.sheet_id, sheetId);
  assert.match(exportOffcut(remnant), /id="SHEET"/);
  assert.match(exportOffcut(JSON.stringify(remnant), { format: 'dxf' }), /\n8\nSHEET\n/);
});

test('quoteLayout measures both contours and applies only the supplied prices', () => {
  const { quote, csv, markdown } = quoteLayout(library, request, layout);
  assert.equal(quote.placed_parts, 2);
  assert.equal(quote.total_pierces, 2);
  assert.ok(Math.abs(quote.net_cut_length_mm - (180 + 50 * Math.PI)) < 1e-6);
  assert.equal(quote.costs, undefined);
  assert.ok(csv.includes(sheetId));
  assert.ok(markdown.includes(sheetId));
  const pricing = { sheet_cost: 25, currency: 'GBP' };
  const priced = quoteLayout(library, request, layout, pricing);
  assert.equal(priced.quote.costs.gross_material_cost, 25);
  assert.equal(priced.quote.costs.currency, 'GBP');
  assert.deepEqual(quoteLayout(library, request, layout, JSON.stringify(pricing)), priced);
  assert.equal(priced.quote.warnings, undefined);
  const unpriced = quoteLayout(library, request, layout, { setup_cost: 5 });
  assert.equal(unpriced.quote.costs.unpriced_sheets[0].sheets, 1);
  assert.match(unpriced.quote.warnings[0], /^1 sheet has no price and is not in the total: /);
  assert.ok(unpriced.markdown.includes(unpriced.quote.warnings[0]));
  const untimed = quoteLayout(library, request, layout, { ...pricing, machine_rate_per_hour: 60, pierce_seconds: 1 });
  assert.equal(untimed.quote.cut_uncounted, true);
  assert.deepEqual(untimed.quote.warnings, ['The cut length is not in the time or the cost. Give the cutting speed to count it.']);
  assert.ok(untimed.markdown.includes(untimed.quote.warnings[0]));
  const cheaper = { request, layout, pricing: { sheet_cost: 20 } };
  const changed = quoteLayout(library, request, layout, pricing, cheaper);
  assert.equal(changed.quote.change.total_cost, 5);
  assert.equal(changed.quote.change.placed_parts, 0);
  assert.match(changed.markdown, /Change since the earlier layout/);
  // Without prices of its own, the earlier sheet costs what the same sheet costs now, wherever that is in the list.
  const [{ id, ...full }] = request.sheets;
  const sheets = [{ width_mm: 100, height_mm: 90, count: 1 }, full];
  const moved = { ...layout, sheets: layout.sheets.map(sheet => ({ ...sheet, stock_id: 'sheet-type-2' })) };
  const costs = { stock_costs: { 'sheet-type-1': 0, 'sheet-type-2': 25 } };
  const same = { request: { ...request, sheets: [full] }, layout: { ...layout, sheets: layout.sheets.map(sheet => ({ ...sheet, stock_id: 'sheet-type-1' })) } };
  assert.equal(quoteLayout(library, { ...request, sheets }, moved, costs, same).quote.change.total_cost, 0);
});

async function findCli() {
  const binary = process.platform === 'win32' ? 'nestbolt.exe' : 'nestbolt';
  const candidates = [process.env.NESTBOLT_CLI, ...(process.env.PATH ?? '').split(delimiter)
    .filter(Boolean).map(dir => join(dir, binary)), join(root, 'target/release', binary)];
  for (const path of candidates.filter(Boolean)) {
    try {
      if ((await stat(path)).isFile()) {
        await access(path, constants.X_OK);
        return path;
      }
    } catch (error) {
      if (!['ENOENT', 'ENOTDIR', 'EACCES', 'EPERM'].includes(error.code)) throw error;
    }
  }
}

test('released CLI validates the layout returned by the package', async t => {
  const cli = await findCli();
  if (!cli) return t.skip('no nestbolt binary: set NESTBOLT_CLI to a nestbolt executable');
  const cwd = await tempDirectory(t);
  for (const [name, document] of Object.entries({ library, request, layout })) {
    await writeFile(join(cwd, name + '.json'), JSON.stringify(document));
  }
  const run = spawnSync(cli, ['validate', '--library', 'library.json', '--request', 'request.json',
    '--layout', 'layout.json'], { cwd, encoding: 'utf8', windowsHide: true });
  if (run.error) throw run.error;
  assert.equal(run.status, 0, run.stderr);
  assert.equal(JSON.parse(run.stdout).valid, true);
});
