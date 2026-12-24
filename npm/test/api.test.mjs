import test, { before } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { access, constants, stat, writeFile } from 'node:fs/promises';
import { delimiter, join } from 'node:path';
import {
  init, importFiles, nameFiles, inspectFiles, importSheet, decodeDrawing, decodeList, addList, inspectJob, estimateSheets,
  nest, nestJob, validate, exportSheet, partNames, partLabels, jobSheet, partsCsv, extractOffcuts, exportOffcut,
  quoteLayout, memoryBytes,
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

test('drawings of one name are told apart, among themselves and beside a library', () => {
  const paths = ['ada/part.svg', 'ben/part.svg', 'lid.svg'];
  const called = nameFiles(paths);
  assert.deepEqual(called.map(({ name, stem }) => [name, stem]), [
    ['ada/part.svg', 'ada/part'], ['ben/part.svg', 'ben/part'], ['lid.svg', 'lid']]);
  const text = svg('<rect width="60" height="30"/>');
  const both = importFiles(called.map(file => ({ ...file, text })));
  assert.deepEqual(both.parts.map(part => part.id), ['ada/part-1', 'ben/part-1', 'lid-1']);
  assert.deepEqual(both.imports.map(file => file.stem), ['ada/part', 'ben/part', undefined]);
  const taken = { files: both.imports.map(file => file.file), ids: both.parts.map(part => part.id) };
  assert.deepEqual(nameFiles(['lid.svg'], taken), [{ name: 'lid (2).svg', stem: 'lid (2)', given_name: 'lid.svg' }]);
  // Without their folders, and without names from nameFiles.
  const alike = importFiles([{ name: 'part.svg', text }, { name: 'part.svg', text }]);
  assert.deepEqual(alike.parts.map(part => part.id), ['part-1', 'part (2)-1']);
});

test('cut layers are chosen for one drawing or for all', () => {
  const on = (layer, width) => `<g id="${layer}"><rect width="${width}" height="9"/></g>`;
  const files = [
    { name: 'door.svg', text: svg(on('PROFILE_THRU', 80) + on('Cut', 20)), layers: ['PROFILE_THRU'] },
    { name: 'lid.svg', text: svg(on('0', 50) + on('Cut', 30)) },
  ];
  const areas = library => library.parts.map(part => part.area_mm2);
  assert.deepEqual(areas(importFiles(files, { layers: ['0'] })), [80 * 9, 50 * 9]);
  assert.throws(() => importFiles([files[1]], { layers: ['PROFILE_THRU'] }), /unknown layer/);
});

test('a scale corrects one drawing or all of them, and solid parts lose their inner lines', () => {
  const text = svg('<rect width="60" height="30"/>');
  const sized = importFiles([{ name: 'a.svg', text, scale: 2 }, { name: 'b.svg', text }], { scale: 0.5 });
  assert.deepEqual(sized.parts.map(part => part.area_mm2), [120 * 60, 30 * 15]);
  assert.deepEqual(sized.imports.map(file => file.report.scale), [2, 0.5]);
  const twice = [{ name: 'door.svg', text: svg('<rect width="60" height="30"/><rect x=".3" y=".3" width="59.4" height="29.4"/>') }];
  const ring = importFiles(twice);
  assert.equal(ring.parts[0].holes.length, 1);
  const [entry] = ring.imports[0].report.entries;
  assert.deepEqual([entry.kind, entry.parts, entry.drawn_twice], ['thin_rings', ['door-1'], true]);
  assert.equal(importFiles(twice, { solid_parts: entry.parts }).parts[0].holes.length, 0);
});

test('a file that is no drawing is refused with what it is', () => {
  const photo = new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 0, 16]);
  assert.throws(() => decodeDrawing('logo.svg', photo), /logo\.svg: this is a photo, not a drawing/);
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

test('a parts list sets quantities and adds rectangles, and a request without parts nests them', () => {
  const bytes = new TextEncoder().encode('Part;Länge;Breite;Anzahl\ntwo-parts-1;;;3\nLeiste;120,5;20;2\n');
  const list = decodeList('order.csv', bytes.buffer);
  assert.deepEqual([list.sheet, list.sheets, list.notes], [null, [], []]);
  const { library: listed, report } = addList(library, 'order.csv', list.text, { sets: 2 });
  assert.deepEqual(report.parts, [{ id: 'two-parts-1', quantity: 6 }, { id: 'Leiste', quantity: 4 }]);
  assert.deepEqual([report.added, report.beside, report.unlisted], [['Leiste'], [], ['two-parts-2']]);
  assert.deepEqual([report.boards, report.problems], [[], []]);
  assert.deepEqual(listed.listed, report.parts);
  const nested = nest(listed, { sheets: request.sheets }, search);
  assert.equal(nested.validation.metrics.placed_parts, 10);
  const { report: unknown } = addList(listed, 'order.csv', 'Name,Qty\nlid,2\n');
  assert.match(unknown.problems[0].reason, /no part is called "lid"/);
  assert.throws(() => decodeList('order.xlsx', new TextEncoder().encode('PK\x03\x04')), /order\.xlsx: .*damaged/);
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
});

test('labels, the job sheet and the table of parts have the same numbers and names', () => {
  const named = { ...request, name: 'Emma <box>', labels: { text: 'name' },
    parts: request.parts.map((p, i) => (i ? p : { ...p, name: 'Lid, oak' })) };
  const names = partNames(library, named);
  assert.deepEqual(names.map(n => n.number), names.map((_, i) => i + 1));
  assert.deepEqual(names[0], { id: request.parts[0].id, number: 1, name: 'Lid, oak' });
  const labels = partLabels(library, named);
  assert.equal(labels.labels[0].text, 'Lid, oak');
  assert.equal(labels.note, '');
  assert.match(labels.labels[0].path, /^M[^Z]*$/);
  assert.notEqual(labels.labels[0].path, labels.labels[0].mirrored_path);
  assert.equal(partLabels(library, request), null);
  assert.match(exportSheet(library, named, layout, sheetId), /<g id="LABEL"/);
  assert.doesNotMatch(exportSheet(library, request, layout, sheetId), /LABEL/);

  const page = jobSheet(library, named, layout, { unit: 'in', files: { [sheetId]: ['box.svg'] } });
  assert.match(page, /^<!DOCTYPE html>[^]*Emma &lt;box&gt;[^]*Size, in[^]*Lid, oak[^]*File: box\.svg/);
  assert.match(jobSheet(library, named, layout), /Size, mm/);
  assert.throws(() => jobSheet(library, named, layout, { units: 'in' }), /unknown field `units`/);
  const table = partsCsv(library, named, layout);
  assert.match(table, /^\ufeffsheet,number,name,id,copies,width_mm,height_mm\r\n1,1,"Lid, oak",/);
  assert.match(partsCsv(library, named, layout, { decimalComma: true }), /\r\n1;1;Lid, oak;/);
  assert.throws(() => partsCsv(library, named, layout, { decimalComma: 'yes' }), { code: 'invalid_argument', field: 'decimalComma' });
});

test('without a place for every part nest throws with the best layout, and returns it when the request allows that', () => {
  // Four plates of 60 x 30 mm cover less than this sheet, but it is 0.1 mm too small for them either way round.
  const [plate] = library.parts;
  const many = { parts: [{ id: plate.id, quantity: 4 }], sheets: [{ width_mm: 60.9, height_mm: 122.9, count: 1 }], spacing_mm: 1 };
  const [error] = [() => nest(library, many, search)].map(run => { try { run(); } catch (cause) { return cause; } });
  assert.equal(error.name, 'NestboltError');
  assert.equal(error.code, 'engine');
  assert.match(error.message, /holds 3 of 4 parts.*Missing: 1 × /s);
  const { layout: found, validation, missing } = error.result;
  assert.equal(found.placements.length, 3);
  assert.equal(validation.valid, false);
  assert.deepEqual([missing.reason, missing.parts[0].missing, missing.metrics.placed_parts], ['not_found', 1, 3]);
  // Nothing is cut from it until the request says so.
  assert.throws(() => exportSheet(library, many, found, found.sheets[0].id), /Missing: 1 × .*allow_missing/s);
  const allowed = { ...many, allow_missing: true };
  const taken = nest(library, allowed, search);
  assert.equal(taken.missing.parts[0].id, plate.id);
  assert.equal(taken.validation.valid, false);
  assert.match(exportSheet(library, allowed, taken.layout, taken.layout.sheets[0].id), /<svg\b/);
  // A nest that is certain to fail is refused at once, with the two areas.
  const hopeless = { ...many, parts: [{ id: plate.id, quantity: 9 }] };
  assert.throws(() => nest(library, hopeless, search),
    ({ result: { missing, layout } }) => missing.area.sheets_needed === 3 && !missing.searched && !layout.placements.length);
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
