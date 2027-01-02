import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { translator, type Table } from '../src/language.js';
import { nest } from './nest.js';

// The app in Chinese (src/language.ts and src/zh.json), which ?lang=zh shows.
const table = (name: string): Table => JSON.parse(readFileSync(new URL(`../src/${name}.json`, import.meta.url), 'utf8'));
const chinese: Table = { ...table('zh'), ...table('zh-engine') };

test('a sentence is found with its values, in the order that Chinese wants', () => {
  const say = translator({
    'Nest': '排样', 'part': '零件', 'folder': '文件夹',
    '{} part{|s} on {} sheet{|s}': '{3} 张板材上有 {1} 个零件',
    'Order {}{ ({} rows)|}': '订单 {1}{2?（{3} 行）}',
    'This {folder|ZIP} is empty.': '此 {1} 是空的。',
    'Copies {needed|ordered}: {}': '{1} {2} 件', 'needed': '需要', 'ordered': '订购',
    'Could not open {}: {}': '无法打开 {1}：{2}',
    'The outline is not closed.': '轮廓未闭合。',
    '{} on {}': '{2} 上有 {1}',
    '{} {sheet|sheets}': '{1} 张板材',
    'Choose a file.{{}| Use whole numbers.}': '选择文件。{2?{2}}{1?}',
  });
  expect(say('Nest')).toBe('排样');
  expect(say(' Nest ')).toBe(' 排样 ');
  expect(say('3 parts on 1 sheet')).toBe('1 张板材上有 3 个零件');
  expect(say('Order A7 (12 rows)')).toBe('订单 A7（12 行）');
  expect(say('Order A7')).toBe('订单 A7');
  expect(say('This folder is empty.')).toBe('此文件夹是空的。');
  expect(say('This ZIP is empty.')).toBe('此 ZIP 是空的。');
  expect(say('Copies needed: 10')).toBe('需要 10 件');
  // A value at the end can be a sentence of its own. A name stays, also one that is a word of the table or reads like a sentence.
  expect(say('Could not open Nest: The outline is not closed.')).toBe('无法打开 Nest：轮廓未闭合。');
  expect(say('Could not open Order of 3.dxf: The outline is not closed.')).toBe('无法打开 Order of 3.dxf：轮廓未闭合。');
  expect(say('Could not open a.dxf: Order of 3.dxf')).toBe('无法打开 a.dxf：Order of 3.dxf');
  // Few words of its own: only with numbers.
  expect(say('3 sheets')).toBe('3 张板材');
  expect(say('Save these sheets')).toBe('Save these sheets');
  // Not in the table: English.
  expect(say('Something new')).toBe('Something new');
  expect(say('plate on layer')).toBe('plate on layer');
  // Sentences that the app put together are looked up one by one, and no value runs from one into the next.
  expect(say('The outline is not closed. Something new. Order A7')).toBe('轮廓未闭合。Something new. 订单 A7');
  expect(say('Could not open a.dxf: The outline is not closed. The outline is not closed.')).toBe('无法打开 a.dxf：轮廓未闭合。轮廓未闭合。');
  // The second choice is not taken for a value of the first.
  expect(say('Choose a file. Use whole numbers.')).toBe('选择文件。');
});

test('the engine says in Chinese why a nest failed', () => {
  const say = translator(chinese);
  const fits = 'part big-1 does not fit any sheet at its allowed rotations while keeping the edge spacing from the usable sheet edges; more time will not help';
  const sizes = '. big-1 is 900.0 × 700.0 mm; the largest sheet has 590.0 × 390.0 mm inside its margins';
  expect(say(fits)).toMatch(/^零件 big-1 在.*增加时间也没有用$/);
  expect(say(fits + sizes)).toContain('big-1 为 900.0 × 700.0 mm；最大的板材在边距以内为 590.0 × 390.0 mm');
  expect(say(`${fits + sizes}. With 1.0 mm reserved at each edge, at most 588.0 × 388.0 mm remain on that sheet`)).toContain('每边留出 1.0 mm 后，该板材最多剩 588.0 × 388.0 mm');
  const leads = '. With its leads the part takes up 590.5 × 391.4 mm; shorter leads or none need less';
  expect(say(`${fits + sizes}. With 1.0 mm reserved at each edge, at most 588.0 × 388.0 mm remain on that sheet${leads}`)).toMatch(/最多剩 588.0 × 388.0 mm。加上引入线后，该零件占 590.5 × 391.4 mm；/);
  expect(say(fits + sizes + leads)).toMatch(/为 590.0 × 390.0 mm。加上引入线后，该零件占 590.5 × 391.4 mm；/);
  const time = 'could not place every part in 5 s: allow more time, more sheets or fewer parts';
  expect(say(time)).toBe('5 秒内未能排入全部零件：请增加时间、增加板材或减少零件');
  expect(say(`${time}. The best layout found holds 7 of 12 parts; at that rate all of them take about 4 sheets`))
    .toBe('5 秒内未能排入全部零件：请增加时间、增加板材或减少零件。找到的最佳排样结果排入了 12 件中的 7 件；按此计算，全部零件约需 4 张板材');
  // Inside another message as well.
  expect(say(`Could not check this edit. Cutting downloads are disabled. ${fits + sizes}`)).not.toMatch(/time will not help|largest sheet/);
  expect(say(`board Cut: ${time}`)).toBe('材料 Cut：5 秒内未能排入全部零件：请增加时间、增加板材或减少零件');
  expect(say('insufficient stock. The parts need at least 480000.0 mm². With 1 sheet, at most 230100.0 mm² is available inside the margins, so more time will not help. '
    + 'At least 3 sheets of the largest size are needed. Add sheets or request fewer parts')).toContain('至少需要 3 张');
});

test('messages that are put together stay readable', () => {
  const say = translator(chinese);
  expect(say('Material USD 12.00 · Machine 3.00 · Setup 1.00 · Total USD 16.00 (USD 1.60/part)')).not.toMatch(/[{}]/);
  expect(say('Cut summary & quote — 3.84 m cut · 12 pierces · USD 20.00, without cutting time'))
    .toBe('切割汇总与报价 — 切割 3.84 m · 穿孔 12 次 · USD 20.00（未计入切割时间）');
  expect(say('3.84 m of cutting is not in the time. Enter the Cut speed to add it.')).toBe('3.84 m 的切割长度未计入时间。输入“切割速度”即可计入。');
  expect(say('3.84 m of cutting is not in the time or this price. Enter the Cut speed to add it.')).toBe('3.84 m 的切割长度未计入时间，也未计入此价格。输入“切割速度”即可计入。');
  expect(say('5 of 40 placed copies')).toBe('已排入的 40 件中找到 5 件');
  expect(say('3 sheets')).toBe('3 张板材');
  expect(say('plate-1 #1 and plate-1 #2 overlap')).toBe('plate-1 #1 与 plate-1 #2 重叠');
  expect(say('Enter a whole number from 1 to 10,000. Use × to remove a part.')).toMatch(/^输入 1 到 10,000 之间的整数。[^A-Za-z]*$/);
  expect(say('Not in this layout: 2 parts of lid.dxf, 1 part of box.svg.')).toBe('不在此排样结果中：2 个零件（lid.dxf）, 1 个零件（box.svg）。');
  expect(say('Not in this layout: Sheet 3 of 5.dxf.')).toBe('不在此排样结果中：Sheet 3 of 5.dxf。');
  expect(say('2 parts of lid.dxf were left out.')).toBe('2 个零件（lid.dxf）已跳过。');
  expect(say(`Found no room for ${Array.from({ length: 90 }, (_, i) => `bracket left (parts-${i}) × 2`).join(', ')}.`)).toMatch(/^未找到空间排入/);
  expect(say('Changes in lid.dxf')).toBe('lid.dxf 的更改');
  // A word that changed on the page changes in the messages that send people to it.
  const locked = say('What is locked or already cut does not fit the settings any more: x. Set the spacing, margins, sheet sizes and rotations as they were for it, or take its Already cut mark back and unlock it.');
  for (const setting of ['Edge spacing {} {}', 'Part spacing {} {}', 'Margin {} {}']) expect(locked).toContain(chinese[setting].split(' ')[0]);
  expect(say('The layout passed its checks, but the repeatable search stopped early. Another run may differ. To allow more time for the same search, raise Wait up to in Advanced.')).not.toMatch(/[A-Za-z]/);
  // The engine's own warnings have no entry: the drawing's name stays with them, whatever it begins with.
  for (const name of ['Sheet 3 of 5.dxf', 'Count down.dxf', 'Setup jig.dxf', 'Keep out left.dxf']) {
    expect(say(name)).toBe(name);
    expect(say(`${name}: 2 layers are used but not defined`)).toBe(`${name}: 2 layers are used but not defined`);
  }
  expect(say('The fixed-sheet search did not apply (sheet separation supports all-parts jobs), so the general search ran instead. The layout is checked the same way.')).not.toMatch(/separation/);
  // What was not cut, with its layer.
  expect(say('Unsupported shape skipped (HATCH on layer 0).')).toMatch(/^已跳过.*HATCH on layer 0/);
  expect(say('a.dxf — Unsupported shape skipped (HATCH on layer 0).')).toMatch(/^a\.dxf — /);
});

test('every Chinese sentence uses only values that the English one has', () => {
  expect(Object.keys(chinese).length).toBeGreaterThan(700);
  for (const [key, to] of Object.entries(chinese)) {
    const braces = key.split('{').length - 1;
    for (const [, n] of to.matchAll(/\{(\d+)[?}]/g)) expect(Number(n), key).toBeLessThanOrEqual(braces);
    expect(to.replace(/\{\d+\?|\{\d+\}|\}/g, ''), key).not.toMatch(/[{}]/);
  }
});

test('no two settings have the same name in Chinese', () => {
  const settings = ['Margin {} {}', 'Part spacing {} {}', 'Edge spacing {} {}', 'Kerf {} {}', '{} Close larger gaps', 'Close gaps up to ({}){}',
    'Time {} s', 'Wait up to {} s', 'Workers {}', 'Seed {}', '{} Repeatable', '{} Quick initial layout',
    '{} Lead-in allowances', 'Lead kerf {} {}', 'Lead length {} {}', 'Lead style {}', 'Outer lead angle {} °', 'Hole lead angle {} °'];
  const names = settings.map((key) => (chinese[key] ?? key).replace(/（?\{\d+\}）?|秒|°/g, '').trim());
  for (const name of names) expect(name).toMatch(/^[\u4e00-\u9fff]+$/);
  expect(names.filter((name, i) => names.indexOf(name) !== i)).toEqual([]);
});

/** Two parts in one DXF drawing, on layers whose names are also words of the app. */
const drawing = { name: 'plates.dxf', mimeType: 'image/vnd.dxf', buffer: Buffer.from(['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4',
  '0', 'ENDSEC', '0', 'SECTION', '2', 'ENTITIES',
  ...[['Cut', 0], ['Part', 100]].flatMap(([layer, left]) => ['0', 'LWPOLYLINE', '8', layer, '90', '4', '70', '1',
    ...[[0, 0], [60, 0], [60, 40], [0, 40]].flatMap(([x, y]) => ['10', Number(left) + x, '20', y])]),
  '0', 'ENDSEC', '0', 'EOF', ''].join('\n')) };

const words = { en: { nest: 'Nest', valid: 'valid', list: 'Cutting list', csv: 'Cutting list CSV', time: 'Time' },
  zh: { nest: '排样', valid: '有效', list: '切割清单', csv: chinese['Cutting list CSV'], time: '排样时间' } };

async function job(page: Page, lang: 'en' | 'zh') {
  const say = words[lang], button = (name: string) => page.getByRole('button', { name, exact: true });
  const saved = async (name: string) => {
    const [file] = await Promise.all([page.waitForEvent('download'), button(name).click()]);
    return { name: file.suggestedFilename(), text: readFileSync(await file.path(), 'latin1') };
  };
  await page.goto(lang === 'zh' ? '/?lang=zh' : '/');
  await page.locator('.drop input[type=file]').setInputFiles(drawing);
  const rows = page.locator('table.parts tbody tr');
  await expect(rows.first()).toBeVisible();
  await rows.first().locator('input[type=number]').first().fill('3');
  await rows.first().locator('select').selectOption({ index: 1 });
  const rotations = await rows.first().locator('select').inputValue();
  await page.getByLabel(say.time).fill('2');
  await button(say.nest).click();
  await expect(page.locator('.summary')).toContainText(say.valid, { timeout: 90_000 });
  const layers = await page.locator('.import-channels label').allTextContents();
  await button(say.list).click();
  const csv = await saved(say.csv);
  await page.keyboard.press('Escape');
  return { csv, rotations, layers };
}

test('the Chinese page nests, chooses rotations and writes the same files as the English one', { tag: '@deploy' }, async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  const english = await job(page, 'en');
  await expect(page.locator('html')).toHaveAttribute('lang', 'en');
  await expect(page.locator('.translation-note')).toHaveCount(0);
  const translated = await job(page, 'zh');
  await expect(page.locator('html')).toHaveAttribute('lang', 'zh-CN');
  await expect(page.locator('.translation-note')).toContainText('中文预览版');
  await expect(page.getByRole('link', { name: '隐私说明', exact: true })).toBeInViewport();
  await expect(page.getByRole('link', { name: '源代码', exact: true })).toBeInViewport();
  expect(translated.csv).toEqual(english.csv);
  // The menu's text is Chinese, and its value is the one the code knows.
  expect(translated.rotations).toBe(english.rotations);
  // A layer called "Cut" or "Part" is a name.
  for (const name of ['Cut', 'Part']) {
    expect(english.layers.some((l) => l.trim().startsWith(name))).toBe(true);
    expect(translated.layers.some((l) => l.trim().startsWith(name))).toBe(true);
  }
  expect(errors).toEqual([]);
});

test("a LightBurn layer's mode is the project's own word", async ({ page }) => {
  const project = fileURLToPath(new URL('../../crates/core/tests/fixtures/roundtrip.lbrn2', import.meta.url));
  const modes = async (address: string) => {
    await page.goto(address);
    await page.locator('.drop input[type=file]').setInputFiles(project);
    await expect(page.locator('.lightburn-layers tbody tr').first()).toBeAttached();
    return page.locator('.lightburn-layers tbody tr td:nth-child(2)').allTextContents();
  };
  const english = await modes('/');
  // "Cut" also heads the column of pieces that are cut already, which is another word in Chinese.
  expect(english).toContain('Cut');
  expect(await modes('/?lang=zh')).toEqual(english);
});

test('an English page does not load the Chinese words', async ({ page }) => {
  const scripts: string[] = [];
  page.on('request', (request) => { if (/\/assets\/chinese-[^/]*\.js$/.test(request.url())) scripts.push(request.url()); });
  await page.goto('/');
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeVisible();
  expect(scripts).toEqual([]);
  await page.goto('/?lang=zh');
  await expect(page.getByRole('button', { name: '排样', exact: true })).toBeVisible();
  expect(scripts).toHaveLength(1);
});

test('the English page opens beside the job, with the rest of the address', async ({ page }) => {
  await page.goto('/?lang=zh&units=in');
  await page.locator('.drop input[type=file]').setInputFiles(drawing);
  await expect(page.locator('table.parts tbody tr').first()).toBeVisible();
  const [english] = await Promise.all([page.waitForEvent('popup'), page.getByRole('link', { name: 'English', exact: true }).click()]);
  await expect(english.getByRole('button', { name: 'Nest', exact: true })).toBeVisible();
  expect(new URL(english.url()).search).toBe('?units=in');
  await expect(page.locator('table.parts tbody tr').first()).toBeVisible();
});

test('the app opens in English when its Chinese words do not load', async ({ page }) => {
  await page.route(/\/assets\/chinese-/, (route) => route.abort());
  await page.goto('/?lang=zh');
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeVisible();
  await expect(page.locator('.translation-note')).toHaveCount(0);
});

test('the line above the Nest button is Chinese for one sheet and for several', async ({ page }) => {
  await page.goto('/?lang=zh');
  await page.locator('.drop input[type=file]').setInputFiles(drawing);
  const ready = page.locator('.ready p').first();
  await expect(ready).toContainText('已就绪');
  expect((await ready.innerText()).replace(/\b(mm|DXF|SVG)\b/g, '')).not.toMatch(/[A-Za-z]{3}/);
  await page.getByLabel('张数').fill('1');
  await expect(ready).toContainText('1 张');
  expect((await ready.innerText()).replace(/\b(mm|DXF|SVG)\b/g, '')).not.toMatch(/[A-Za-z]{3}/);
});

test('what the page says while it searches and checks the leads is Chinese', async ({ page }) => {
  await page.goto('/?lang=zh');
  await page.locator('.drop input[type=file]').setInputFiles(drawing);
  await expect(page.locator('.ready p').first()).toContainText('已就绪');
  // Searches that find nothing, and on 'leads' begin to check their leads.
  await page.evaluate(() => {
    const send = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (message) {
      if (message.type !== 'nest') return send.call(this, message);
      const data = { id: message.id, type: 'progress', t: 1, material: 1, stage: 'leads' };
      window.addEventListener('leads', () => this.dispatchEvent(new MessageEvent('message', { data })));
    };
  });
  await page.getByRole('button', { name: '排样', exact: true }).click();
  const pending = page.locator('.pending');
  await expect(pending).toContainText(/正在查找首个排样结果… \d+ 秒/);
  await page.evaluate(() => window.dispatchEvent(new Event('leads')));
  await expect(pending).toContainText(/正在校验引入线… \d+ 秒/);
  await expect(page.locator('.run')).toContainText(/正在校验引入线… \d+ 秒/);
});

test('names stay as they are in the parts, the order and the printed list', async ({ page }) => {
  const [name, job] = ['Sheet 3 of 5.dxf', 'Cut'];
  await page.goto('/?lang=zh');
  await page.locator('.drop input[type=file]').setInputFiles([{ ...drawing, name }, { name: 'order.csv', mimeType: 'text/csv', buffer: Buffer.from(`file,qty\n${name},2\n`) }]);
  await expect(page.getByRole('dialog')).toContainText(name);
  expect(await page.getByRole('dialog').innerText()).not.toContain('板材 3 of 5');
  await page.keyboard.press('Escape');
  await expect(page.locator('.import-channels summary').first()).toContainText(name);
  await page.locator('header input').first().fill(job);
  await page.getByLabel('排样时间').fill('1');
  await page.getByRole('button', { name: '排样', exact: true }).click();
  await expect(page.locator('.summary')).toContainText('有效', { timeout: 90_000 });
  await page.getByRole('button', { name: '切割清单', exact: true }).click();
  await expect(page.getByRole('dialog').locator('h3').first()).toHaveText(job);
  expect(await page.locator('.paper-job').first().textContent()).toMatch(/^Cut · /);
});
