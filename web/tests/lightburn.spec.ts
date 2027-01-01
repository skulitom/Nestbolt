import { expect, test } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { exportFilename, fileStem } from '../src/export-names.js';
import type { Library } from '../src/types.js';
import { unzip } from '../src/zip.js';
import { makeZip } from './make-zip.js';
import { nest } from './nest.js';

const fixture = fileURLToPath(new URL('../../crates/core/tests/fixtures/roundtrip.lbrn2', import.meta.url));
const source = readFileSync(fixture, 'utf8');

test('standalone LightBurn strokes nest and download as unchanged open paths', async ({ page }, info) => {
  const fixture = fileURLToPath(new URL('../../crates/core/tests/fixtures/open-lines.lbrn2', import.meta.url));
  const original = readFileSync(fixture, 'utf8');
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(fixture);
  await expect(page.locator('table.parts tbody tr')).toHaveCount(4);
  const sheet = page.locator('fieldset.sheet-row').first();
  await sheet.getByLabel('Width').fill('100');
  await sheet.getByLabel('Height').fill('80');
  await sheet.getByLabel('Margin').fill('0');
  await page.getByLabel('Edge spacing').fill('1');
  await page.getByLabel('Part spacing').fill('1');
  // This checks preservation; a busy CI host need not pack in one wall second.
  await page.getByLabel('Time').fill('10');
  await page.getByText('Advanced').click();
  await page.getByLabel('Workers').fill('1');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.locator('.summary, [role=alert]').first()).toBeVisible({ timeout: 90_000 });
  expect(await page.getByRole('alert').allTextContents()).toEqual([]);
  await expect(page.locator('.summary')).toContainText('4/4');
  await expect(page.locator('.summary')).toContainText('valid');
  const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP', exact: true }).click()]);
  await download.saveAs(info.outputPath('open-lines.zip'));
  const files = entries(await download.path());
  const saved = JSON.parse(files.get('project.json')!);
  expect(saved.library.lightburn.xml).toBe(original);
  expect(saved.result.validation.valid).toBe(true);
  const outputs = [...files.entries()].filter(([name]) => name.endsWith('.lbrn2')).map(([, text]) => text);
  expect(outputs.length).toBeGreaterThan(0);
  await page.evaluate(({ original, outputs }) => {
    const parser = new DOMParser();
    const before = parser.parseFromString(original, 'text/xml');
    const originals = Array.from(before.querySelectorAll('Shape[Type="Path"]'));
    const exported = outputs.flatMap(xml => Array.from(parser.parseFromString(xml, 'text/xml').querySelectorAll('Shape[Type="Path"]')));
    if (exported.length !== originals.length) throw new Error('Missing or repeated open cut');
    for (const shape of originals) {
      const copies = exported.filter(s => s.getAttribute('Label') === shape.getAttribute('Label'));
      if (copies.length !== 1) throw new Error('Open cut identity changed');
      for (const tag of ['VertList', 'PrimList']) {
        if (copies[0].querySelector(tag)?.outerHTML !== shape.querySelector(tag)?.outerHTML) throw new Error('Open path geometry changed');
      }
    }
  }, { original, outputs });
});

test('LightBurn repair instructions reject incomplete replacements and allow a supported re-import', async ({ page }) => {
  await page.goto('/');
  const input = page.locator('.drop input[type=file]');
  const upload = (text: string) => input.setInputFiles({ name: 'repair.lbrn2', mimeType: 'application/xml', buffer: Buffer.from(text) });
  for (const [file, message] of [
    ['uncached-text.lbrn2', 're-save text in LightBurn'],
    ['mixed-fixed.lbrn2', 'group movable artwork separately'],
  ]) {
    await upload(source);
    await expect(page.locator('table.parts tbody tr')).toHaveCount(3);
    await upload(readFileSync(fileURLToPath(new URL(`../../crates/core/tests/fixtures/${file}`, import.meta.url)), 'utf8'));
    await expect(page.getByRole('alert')).toContainText(message);
    await expect(page.locator('table.parts tbody tr')).toHaveCount(0);
    await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeDisabled();
    await expect(page.getByRole('button', { name: 'LightBurn', exact: true })).toHaveCount(0);
  }
  await upload(source);
  await expect(page.getByRole('alert')).toHaveCount(0);
  await expect(page.locator('table.parts tbody tr')).toHaveCount(3);
});

test('LightBurn leads download separate cutting files and preserve the editable group', async ({ page }, info) => {
  const fixture = fileURLToPath(new URL('../../crates/core/tests/fixtures/lead-group.lbrn2', import.meta.url));
  const original = readFileSync(fixture,'utf8');
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(fixture);
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await page.getByLabel('Quantity of lead-group-unit-1').fill('2');
  const sheet = page.locator('fieldset.sheet-row').first();
  await sheet.getByLabel('Width').fill('150');
  await sheet.getByLabel('Height').fill('100');
  await sheet.getByLabel('Margin').fill('0');
  await page.getByLabel('Edge spacing').fill('1');
  await page.getByLabel('Part spacing').fill('0.2');
  await page.getByLabel('Time').fill('1');
  await page.getByText('Advanced').click();
  await page.getByLabel('Workers').fill('1');
  await page.getByLabel('Lead-in allowances', { exact:true }).check();
  await expect(page.getByRole('button', { name:'Nest', exact:true })).toBeDisabled();
  await page.getByLabel('Lead kerf').fill('0.2');
  await expect(page.getByText('Download the cutting SVG or DXF', { exact:false })).toBeVisible();
  await page.getByRole('button', { name:'Nest', exact:true }).click();
  await expect(page.locator('.summary, [role=alert]').first()).toBeVisible({ timeout:90_000 });
  await expect(page.getByRole('alert')).toHaveCount(0);
  await expect(page.locator('.lead-report')).toContainText('8/10 contours have checked space');
  await expect(page.locator('.lead-report')).toContainText('2 need manual attention');
  await expect(page.locator('.lead-report')).toContainText('Open cutting contour');
  const [svg] = await Promise.all([page.waitForEvent('download'),page.getByRole('button',{name:'Cutting SVG',exact:true}).click()]);
  expect(svg.suggestedFilename()).toBe('lead-group_sheet-0-cuts.svg');
  const svgText = readFileSync(await svg.path(),'utf8');
  const [dxf] = await Promise.all([page.waitForEvent('download'),page.getByRole('button',{name:'Cutting DXF',exact:true}).click()]);
  expect(dxf.suggestedFilename()).toBe('lead-group_sheet-0-cuts.dxf');
  const [project] = await Promise.all([page.waitForEvent('download'),page.getByRole('button',{name:'Project ZIP',exact:true}).click()]);
  await project.saveAs(info.outputPath('lead-group.zip'));
  const files=entries(await project.path());
  const saved=JSON.parse(files.get('project.json')!);
  expect(saved.library.lightburn.xml).toBe(original);
  expect(saved.result.lead_in.validation.source_checked).toBe(true);
  expect(saved.result.lead_in.validation.coverage).toEqual({expected_contours:10,reserved_contours:8,flagged_contours:2});
  expect(files.get('sheets/lead-group_sheet-0-cuts.svg')).toBe(svgText);
  expect(files.get('sheets/lead-group_sheet-0-cuts.dxf')).toBe(readFileSync(await dxf.path(),'utf8'));
  await page.evaluate(({ original, output, cuts }) => {
    const parser=new DOMParser();
    const before=parser.parseFromString(original,'text/xml');
    const after=parser.parseFromString(output,'text/xml');
    const sourceChildren=before.querySelector('Children')!.outerHTML;
    const groups=after.querySelectorAll('LightBurnProject > Shape[Type="Group"] > Children');
    if(groups.length !== 2 || Array.from(groups).some(g=>g.outerHTML!==sourceChildren)) throw new Error('Editable group children changed');
    for(const setting of Array.from(before.querySelectorAll('CutSetting'))) {
      if(!Array.from(after.querySelectorAll('CutSetting')).some(s=>s.outerHTML===setting.outerHTML)) throw new Error('Cut settings changed');
    }
    const svg=parser.parseFromString(cuts,'image/svg+xml');
    const paths=svg.querySelectorAll('#CUT path');
    if(paths.length!==2) throw new Error('Rigid copy coverage changed');
    for(const path of Array.from(paths)) {
      const d=path.getAttribute('d')!;
      if((d.match(/M/g)||[]).length!==5 || (d.match(/Z/g)||[]).length!==4) throw new Error('Original cut coverage or open path changed');
    }
    if(svg.querySelector('#SHEET')) throw new Error('Unexpected sheet outline in cutting file');
    if(!svg.querySelector('#LEADIN')) throw new Error('Missing lead review paths');
  },{original,output:files.get('sheets/lead-group_sheet-0.lbrn2')!,cuts:svgText});
  await page.locator('.results').evaluate(el=>el.scrollTo(0,el.scrollHeight));
  await page.screenshot({path:info.outputPath('lead-group.png'),fullPage:true});
});

test('legacy LightBurn paths become editable modern sheet files', async ({ page }, info) => {
  const legacy = fileURLToPath(new URL('../../crates/core/tests/fixtures/legacy.lbrn', import.meta.url));
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(legacy);
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await page.getByLabel('Quantity of legacy-unit-1').fill('2');
  const sheet = page.locator('fieldset.sheet-row').first();
  await sheet.getByLabel('Width').fill('34');
  await sheet.getByLabel('Height').fill('14');
  await sheet.getByLabel('Margin').fill('0');
  await page.getByLabel('Edge spacing').fill('0.5');
  await page.getByLabel('Time').fill('1');
  await page.getByText('Advanced').click();
  await page.getByLabel('Workers').fill('1');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.locator('.summary, .error').first()).toBeVisible({ timeout: 90_000 });
  await expect(page.locator('.error')).toHaveCount(0);
  await expect(page.locator('.summary')).toContainText('valid');
  await expect(page.locator('.summary')).toContainText('2/2');
  await expect(page.getByRole('button', { name: 'LightBurn', exact: true })).toHaveCount(2);
  const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Download all sheets (ZIP)' }).click()]);
  await download.saveAs(info.outputPath('legacy-sheets.zip'));
  const files = entries(await download.path());
  expect(files.size).toBe(2);
  const checked = await page.evaluate(outputs => outputs.map(xml => {
    const doc = new DOMParser().parseFromString(xml, 'text/xml');
    return {
      valid: !doc.querySelector('parsererror'), version: doc.documentElement.getAttribute('FormatVersion'),
      vertices: doc.querySelectorAll('VertList').length, primitives: doc.querySelectorAll('PrimList').length,
      retained: doc.querySelector('V[Future]')?.getAttribute('Future'), start: doc.querySelector('Shape[StartV]')?.getAttribute('StartV'),
      opaque: doc.querySelector('Unknown V')?.getAttribute('vx'),
    };
  }), [...files.values()]);
  for (const value of checked) expect(value).toEqual({ valid: true, version: '1', vertices: 2, primitives: 2, retained: 'a & b', start: '1', opaque: 'opaque' });
  await page.screenshot({ path: info.outputPath('legacy-layout.png'), fullPage: true });
});

function entries(path: string): Map<string, string> {
  const data = readFileSync(path), files = new Map<string, string>();
  for (let at = 0; data.readUInt32LE(at) === 0x04034b50;) {
    expect(data.readUInt16LE(at + 8)).toBe(0);
    const size = data.readUInt32LE(at + 18), length = data.readUInt16LE(at + 26);
    const start = at + 30 + length + data.readUInt16LE(at + 28);
    files.set(data.subarray(at + 30, at + 30 + length).toString('utf8'), data.subarray(start, start + size).toString('utf8'));
    at = start + size;
  }
  return files;
}

test('LightBurn rigid units nest and download as editable per-sheet projects', async ({ page }, info) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(fixture);
  await expect(page.locator('table.parts tbody tr')).toHaveCount(3);
  const group = page.locator('table.parts tbody tr').filter({ hasText: 'roundtrip-unit-1' });
  await expect(group).toContainText('2.0 cm²');
  expect((await group.locator('.thumb path').getAttribute('d'))!.match(/M/g)).toHaveLength(2);
  await expect(page.getByText('LightBurn layers — preserved')).toBeVisible();
  await expect(page.locator('.import-channels tbody tr').first()).toContainText('0.2');
  await expect(page.getByLabel('Include sheet outline on T1')).toBeChecked();
  await expect(page.locator('.warnings')).toContainText('spacing is not changed automatically');
  await page.getByLabel('Quantity of roundtrip-unit-1').fill('2');
  await page.getByLabel('Allow mirroring roundtrip-unit-1').check();
  const sheet = page.locator('fieldset.sheet-row').first();
  await sheet.getByLabel('Width').fill('34');
  await sheet.getByLabel('Height').fill('24');
  await sheet.getByLabel('Margin').fill('0');
  await page.getByLabel('Edge spacing').fill('0.5');
  await page.getByLabel('Time').fill('1');
  await page.getByText('Advanced').click();
  await page.getByLabel('Workers').fill('1');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.locator('.summary, .error').first()).toBeVisible({ timeout: 90_000 });
  await expect(page.locator('.error')).toHaveCount(0);
  await expect(page.locator('.summary')).toContainText('valid');
  await expect(page.locator('.summary')).toContainText('4/4');
  const buttons = page.getByRole('button', { name: 'LightBurn', exact: true });
  const count = await buttons.count();
  expect(count).toBeGreaterThanOrEqual(2);
  await expect(page.getByRole('button', { name: 'SVG', exact: true })).toHaveCount(0);
  const [first] = await Promise.all([page.waitForEvent('download'), buttons.first().click()]);
  expect(first.suggestedFilename()).toBe('roundtrip_sheet-0.lbrn2');
  const firstText = readFileSync(await first.path(), 'utf8');
  const [all] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Download all sheets (ZIP)' }).click()]);
  const files = entries(await all.path());
  await all.saveAs(info.outputPath('sheets.zip'));
  expect(files.size).toBe(count);
  expect(files.get('sheets/roundtrip_sheet-0.lbrn2')).toBe(firstText);
  for (let i = 0; i < count; ++i) expect(files.has(`sheets/roundtrip_sheet-${i}.lbrn2`)).toBe(true);
  const checked = await page.evaluate(({ source, outputs }) => {
    const parser = new DOMParser();
    const original = parser.parseFromString(source, 'text/xml');
    const settings = Array.from(original.documentElement.children).filter(e => e.tagName !== 'Shape').map(e => e.outerHTML);
    let groups = 0, texts = 0, bitmaps = 0;
    for (const xml of outputs) {
      const doc = parser.parseFromString(xml, 'text/xml');
      if (doc.querySelector('parsererror')) throw new Error('Malformed output XML');
      if (doc.documentElement.getAttribute('MirrorX') !== 'True') throw new Error('Origin changed');
      const kept = Array.from(doc.documentElement.children).filter(e => e.tagName !== 'Shape').map(e => e.outerHTML);
      if (JSON.stringify(kept) !== JSON.stringify(settings)) throw new Error('Project settings changed');
      const outline = doc.querySelector('Shape[Type="Rect"][CutIndex="30"][W="34"][H="24"]');
      if (!outline) throw new Error('Missing T1 outline');
      if (!doc.querySelector('Shape[Type="Rect"][CutIndex="30"][W="3"][H="4"]')) throw new Error('Fixed shape lost');
      for (const g of Array.from(doc.querySelectorAll('Shape[Type="Group"]'))) {
        ++groups;
        if (g.querySelector('Children')!.outerHTML !== original.querySelector('Children')!.outerHTML) throw new Error('Group children changed');
      }
      for (const text of Array.from(doc.querySelectorAll('Shape[Type="Text"]'))) {
        ++texts;
        if (text.querySelector('BackupPath')!.outerHTML !== original.querySelector('BackupPath')!.outerHTML) throw new Error('Text cache lost');
      }
      for (const bitmap of Array.from(doc.querySelectorAll('Shape[Type="Bitmap"]'))) {
        ++bitmaps;
        const hash = bitmap.getAttribute('SourceHash');
        if (!Array.from(doc.querySelectorAll('Shape[Type="Bitmap"]')).some(b => b.getAttribute('SourceHash') === hash && b.hasAttribute('Data'))) throw new Error('Shared bitmap data lost');
      }
    }
    return { groups, texts, bitmaps };
  }, { source, outputs: [...files.values()] });
  expect(checked).toEqual({ groups: 2, texts: 1, bitmaps: 2 });
  await page.screenshot({ path: info.outputPath('lightburn-layout.png'), fullPage: true });
  await page.getByText('LightBurn layers — preserved').scrollIntoViewIfNeeded();
  await page.screenshot({ path: info.outputPath('lightburn-layers.png'), fullPage: true });
  await page.getByLabel('Include sheet outline on T1').uncheck();
  const [without] = await Promise.all([page.waitForEvent('download'), buttons.first().click()]);
  expect(readFileSync(await without.path(), 'utf8')).not.toMatch(/Type="Rect"[^>]*W="34"[^>]*H="24"/);
  const [project] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP' }).click()]);
  await project.saveAs(info.outputPath('project.zip'));
  const saved = JSON.parse(entries(await project.path()).get('project.json')!);
  expect(saved.library.lightburn.xml).toBe(source);
  expect(saved.library.parts[0].components).toHaveLength(2);
  expect(saved.lightburnOutline).toBe(false);
  expect(saved.result.validation.valid).toBe(true);
});


test('a LightBurn sheet keeps its file name when another one is cut and the job goes on', async ({ page }, info) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(fixture);
  await page.getByLabel('Quantity of roundtrip-unit-1').fill('2');
  const sheet = page.locator('fieldset.sheet-row').first();
  await sheet.getByLabel('Width').fill('34');
  await sheet.getByLabel('Height').fill('24');
  await sheet.getByLabel('Margin').fill('0');
  await page.getByLabel('Edge spacing').fill('0.5');
  await page.getByLabel('Time').fill('1');
  await page.getByText('Advanced').click();
  await page.getByLabel('Workers').fill('1');
  const files = async () => {
    const [zip] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: /^Download .*ZIP/ }).click()]);
    return new Map([...entries(await zip.path())].filter(([name]) => name.endsWith('.lbrn2')));
  };
  await nest(page);
  const first = await files();
  expect(first.size).toBeGreaterThanOrEqual(2);
  const last = first.size - 1, cut = `sheets/roundtrip_sheet-${last}.lbrn2`;
  expect([...first.keys()].at(-1)).toBe(cut);
  await page.getByLabel(`sheet-${last} is already cut`).check();
  const left = await files();
  expect([...left.keys()]).toEqual([...first.keys()].filter((name) => name !== cut));

  // Saved and opened again on the way, as a job is that waits for the next order.
  const [saved] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP', exact: true }).click()]);
  await saved.saveAs(info.outputPath('job.zip'));
  await page.reload();
  await page.locator('input[accept=".zip"]').setInputFiles(info.outputPath('job.zip'));
  await expect(page.getByLabel(`sheet-${last} is already cut`)).toBeChecked();
  await page.getByLabel('Time').fill('1');
  await page.getByLabel('Quantity of roundtrip-unit-1').fill('3');
  await nest(page);
  const next = await files();
  expect(next.size).toBeGreaterThanOrEqual(last);
  expect([...next.keys()]).not.toContain(cut);
  await page.getByRole('button', { name: 'Cutting list', exact: true }).click();
  const list = page.getByRole('dialog');
  for (const name of next.keys()) {
    const file = name.slice('sheets/'.length);
    await expect(list).toContainText(file);
    await expect(list).toContainText(/sheet-\d+/.exec(file)![0]);
  }
});

test('two sheets with ids from elsewhere that make one file name never become one file in the ZIP', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(fixture);
  await page.getByLabel('Quantity of roundtrip-unit-1').fill('2');
  const sheet = page.locator('fieldset.sheet-row').first();
  await sheet.getByLabel('Width').fill('34');
  await sheet.getByLabel('Height').fill('24');
  await sheet.getByLabel('Margin').fill('0');
  await page.getByLabel('Edge spacing').fill('0.5');
  await page.getByLabel('Time').fill('1');
  await nest(page);
  const [saved] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP', exact: true }).click()]);
  const text = new TextDecoder().decode(unzip(new Uint8Array(readFileSync(await saved.path()))).get('project.json'));
  const data = text.replaceAll('"sheet-0"', '"a:1"').replaceAll('"sheet-1"', '"a*1"');
  const zip = Buffer.from(await makeZip([{ name: 'project.json', data }]));
  await page.locator('input[accept=".zip"]').setInputFiles({ name: 'job.zip', mimeType: 'application/zip', buffer: zip });
  await expect(page.getByLabel('a:1 is already cut')).toBeVisible();
  await page.getByRole('button', { name: 'Download all sheets (ZIP)' }).click();
  await expect(page.getByText('Two sheets would be saved as roundtrip_a-1.lbrn2. Give them other ids')).toBeVisible({ timeout: 30_000 });
  // The project itself can always be saved, with a file for each sheet.
  await page.getByRole('button', { name: 'Back to job' }).click();
  const [again] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP', exact: true }).click()]);
  expect([...entries(await again.path()).keys()].filter((name) => name.endsWith('.lbrn2')).slice(0, 2)).toEqual(['sheets/roundtrip_a-1.lbrn2', 'sheets/2-roundtrip_a-1.lbrn2']);
});

test('no LightBurn file has a name that v0.7.0 gave to another sheet', () => {
  const library = { version: 1 as const, tolerance: 0.1, parts: [], warnings: [], lightburn: { file: 'lb-01.lbrn2' } } as unknown as Library;
  // Those counted the sheets from 1: a job half cut with them must not write the next sheet over one of them.
  for (const id of ['sheet-0', 'sheet-1', 'sheet-12']) for (const format of ['lbrn2', 'svg', 'dxf'] as const) {
    expect(exportFilename(library, id, format)).toBe(`lb-01_${id}${format === 'lbrn2' ? '' : '-cuts'}.${format}`);
    expect(exportFilename(library, id, format)).not.toMatch(/-sheet-\d+(-cuts)?\./);
  }
  // Ids of a layout from elsewhere, as in the engine's test.
  expect(exportFilename(library, 'plate:1/a*b', 'lbrn2')).toBe('lb-01_plate-1-a-b.lbrn2');
});

test('a LightBurn file keeps the name of its project in every script, as in the engine', () => {
  // The list of crates/core/tests/project_lightburn.rs. A name from a Mac has its accents as marks of their own.
  for (const [file, name] of [
    ['法兰盘.lbrn2', '法兰盘'],
    ['Полка 2.lbrn2', 'Полка-2'],
    ['cafe\u0301 Übersicht.lbrn2', 'cafe\u0301-Übersicht'],
    ['दरवाज़ा.lbrn2', 'दरवाज़ा'],
    ['กล่อง.lbrn2', 'กล่อง'],
    ['棚板（大）\u30006㎜.lbrn2', '棚板（大）-6㎜'],
    ['Platte Ø50×3, v1.2 [neu]:*?.lbrn2', 'Platte-Ø50×3--v1-2--neu----'],
    ['a\x7fb\x85c\xa0d\u2028e.lbrn', 'a-b-c-d-e'],
    ['a\u200bb\u200dc\u202ed\u2066e\ufefff\u2010g.lbrn', 'a-b-c-d-e-f\u2010g'],
    ['a\xadb\u061cc\u180ed.lbrn', 'a-b-c-d'],
  ]) expect(exportFilename({ lightburn: { file } } as unknown as Library, 's0', 'lbrn2')).toBe(`${name}_s0.lbrn2`);
  // The project's own name, in front of the other files, keeps its marks too.
  for (const name of ['cafe\u0301', 'दरवाज़ा', 'กล่อง']) expect(fileStem(name, 'none')).toBe(name);
});

test('LightBurn import diagnostics describe fallback geometry and survive a project download', async ({ page }, info) => {
  const fixture = fileURLToPath(new URL('../../crates/core/tests/fixtures/native-diagnostics.lbrn2', import.meta.url));
  const original = readFileSync(fixture, 'utf8');
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(fixture);
  await expect(page.locator('table.parts tbody tr')).toHaveCount(4);
  await page.getByText(/Show all import messages/).click();
  const all = page.locator('details').filter({ has: page.locator('summary', { hasText: 'Show all import messages' }) });
  for (const message of ['LightBurn shape 2 (Path): nesting uses a bounding rectangle', 'LightBurn shape 5 (Text): nesting uses a bounding rectangle', 'LightBurn shape 7 (Bitmap): nesting uses a bounding rectangle', 'native endpoint fallback for missing Bezier control points', 'straight line segments with both controls absent: 1', 'using embedded cached font outlines', 'local fonts are not consulted']) {
    const item = all.locator('li').filter({ hasText: message }).first();
    await item.scrollIntoViewIfNeeded();
    await expect(item).toBeVisible();
    await expect(item).toBeInViewport();
  }
  await expect(all).not.toContainText('LightBurn shape 1 (Text): nesting uses a bounding rectangle');
  await expect(all).not.toContainText('LightBurn shape 3 (Path): nesting uses a bounding rectangle');
  const messages = await all.locator('li').allTextContents();
  expect(new Set(messages).size).toBe(messages.length);
  const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP', exact: true }).click()]);
  const path = info.outputPath('native-diagnostics.zip');
  await download.saveAs(path);
  const saved = JSON.parse(entries(path).get('project.json')!);
  expect(saved.library.lightburn.xml).toBe(original);
  expect(saved.library.warnings).toEqual(messages);
  await all.locator('li').last().scrollIntoViewIfNeeded();
  await page.screenshot({ path: info.outputPath('native-diagnostics.png'), fullPage: true });
});

test('common-line cutting left on from before says that a LightBurn file needs it off', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Common-line cutting', { exact: true }).check();
  await page.getByLabel('Kerf').fill('0.2');
  await page.locator('.drop input[type=file]').setInputFiles(fixture);
  await expect(page.locator('table.parts tbody tr').first()).toBeVisible();
  const nest = page.getByRole('button', { name: 'Nest', exact: true }), bar = page.locator('.run-bar');
  await expect(nest).toBeDisabled();
  await expect(bar).toContainText('Turn off Common-line cutting to nest a LightBurn file.');
  await page.getByLabel('Common-line cutting', { exact: true }).uncheck();
  await expect(nest).toBeEnabled();
  await expect(bar).not.toContainText('Turn off');
});
