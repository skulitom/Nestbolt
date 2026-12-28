import { expect, test } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { groupReports, summarise, summaryText } from '../workshop/summary.js';
import { openReport, readReport, type Report } from '../workshop/read-report.js';
import { questions, trialReport, type Run } from '../workshop/report.js';
import { issues } from '../workshop/review.js';
import { drawings, type Stage } from '../workshop/sample.js';
import type { Attempt } from '../workshop/timing.js';

test.use({ offline: true, launchOptions: { firefoxUserPrefs: { 'security.fileuri.strict_origin_policy': true } } });

// Synthetic inputs to the scoring rules only. No participant data.
function match(stage: Stage = 'first'): Attempt {
  const counts = drawings.map(d => d[stage]);
  return { checks: 1, elapsedMs: 299_999, outcome: {
    counts, differences: 0, pieces: stage === 'first' ? 50 : 5, sheets: [stage === 'first' ? 'sheet-0' : 'sheet-1'], linked: true,
  } };
}

function fixture(n: number, change: Partial<Run> = {}) {
  return trialReport({ build: '01234567', runId: n.toString(16).padStart(32, '0'), session: 'operator',
    help: 'alone', difficulty: '', method: '', rotation: '', sorting: '', notes: '', tasks: { first: match() }, ...change });
}

const checked = (report: unknown) => readReport(JSON.stringify(report));

test('first attempt decisions are recalculated, with unknown timing kept separate', () => {
  const runs = [
    fixture(1, { tasks: { first: match(), revision: match('revision') }, difficulty: 'Opening the drawings' }),
    fixture(2, { tasks: { first: { ...match(), elapsedMs: 300_000 } } }),
    fixture(3, { help: 'assisted', difficulty: 'Opening the drawings' }),
    fixture(4, { tasks: { first: { ...match(), elapsedMs: null } } }),
    fixture(5, { tasks: { first: { checks: 0, elapsedMs: null, problem: 'stopped' } } }),
    fixture(6, { session: 'practice', difficulty: 'Other' }),
    fixture(7, { session: 'automated', difficulty: 'Other' }),
  ].map(checked);
  const { totals, observations, unscored } = summarise(runs);
  expect(totals).toEqual({ 'Operator attempts': 5, 'Target met': 1, 'Target missed': 3, 'Timing unavailable': 1 });
  expect(observations[0][1]).toEqual([['Opening the drawings', 2]]);
  expect(unscored).toContain('1 practice · 1 automated');
  expect(summaryText(groupReports(runs), 0)).toContain('Missed only on time · 1');
  expect(summaryText(groupReports(runs), 0)).toContain('Correct additions on first submission · 1 of 1');
  expect(() => checked({ ...runs[1], decision: 'Target met' })).toThrow('decision');
});

test('a retry remains a miss and keeps the original reason, even after a linked export', () => {
  const first: Attempt = { ...match(), checks: 2, firstCheck: { problem: 'unverified file', issue: 'project', elapsedMs: 8_000 } };
  const r = checked(fixture(0, { tasks: { first, revision: { checks: 0, problem: 'skipped', elapsedMs: null } } }));
  const text = summaryText(groupReports([r]), 0);
  expect(r.decision).toBe('Target missed');
  expect(text).toContain('Correct first ZIP · 0 of 1');
  expect(text).toContain('Corrected after a retry · 1');
  expect(text).toContain('Editable project instead of cutting files');
  expect(text).toContain('No revisions attempted');
  expect(text).not.toContain('1 linked');
});

test('count a copy once, keep conflicting answers out, and separate builds', () => {
  const original = fixture(1);
  const changed = fixture(1, { help: 'assisted' });
  const another = fixture(2, { build: 'abcdef12' });
  const same = checked(JSON.parse(JSON.stringify(original, null, 2)));
  const groups = groupReports([original, same, changed, another].map(checked));
  expect([...groups.copies]).toEqual([[1, 0]]);
  expect([...groups.conflicts]).toEqual([0, 2]);
  expect([...groups.builds.keys()]).toEqual(['abcdef12']);
  const resolved = groupReports([original, same, another, fixture(3)].map(checked));
  expect(resolved.builds.get('01234567')).toHaveLength(2);
  expect(resolved.builds.get('abcdef12')).toHaveLength(1);
});

test('old reports are readable without a new ID or delay answer and do not invent linked orders', () => {
  const r = fixture(1, { runId: undefined, session: 'automated' });
  const old = { ...r, difficulty: undefined };
  expect(checked(old).difficulty).toBe('');
  expect(groupReports([checked(old), checked(old)]).copies.size).toBe(1);
  expect(summaryText(groupReports([checked(old)]), 0)).toContain('No first-time operator reports.');
  const first = match();
  first.outcome!.linked = undefined;
  const prototype = { ...fixture(0, { runId: undefined, tasks: { first } }),
    elapsedSource: 'Original local download time minus task start. Null means unverified.' };
  expect(summaryText(groupReports([checked(prototype)]), 0)).toContain('0 linked · 0 manual · 1 unknown');
});

test('damaged reports cannot pass with a copied decision, mixed samples or inconsistent submissions', async () => {
  for (const change of [
    (r: Report) => { r.tasks.first.outcome!.counts[0]++; r.tasks.first.outcome!.counts[1]--; },
    (r: Report) => { r.tasks.first.outcome!.counts.pop(); },
    (r: Report) => { r.tasks.first.outcome!.pieces--; },
    (r: Report) => { r.tasks.first.outcome!.sheets = ['sheet-0', 'sheet-0']; },
    (r: Report) => { r.tasks.revision!.outcome!.sheets = ['sheet-0']; },
    (r: Report) => { r.tasks.first.elapsedMs = -1; },
    (r: Report) => { r.tasks.first.elapsedMs = 5.5; },
    (r: Report) => { r.tasks.first.checks = 2; },
    (r: Report) => { r.tasks.first.firstCheck = match(); },
    (r: Report) => { r.tasks.first.problem = 'unverified file'; },
    (r: Report) => { r.sample.reverse(); },
    (r: Report) => { r.target = 'a different target'; },
    (r: Report) => { r.method = 'private-filename.dxf'; },
    (r: Report) => { r.build = 'other computer'; },
    (r: Report) => { r.notes = 'x'.repeat(601); },
    (r: Report) => { r.runId = 'other'; },
  ]) {
    const r = fixture(8, { tasks: { first: match(), revision: match('revision') } });
    change(r);
    expect(() => checked(r)).toThrow();
  }
  await expect(openReport(new File(['x'.repeat(65537)], 'large.json'))).rejects.toThrow('Too large');
  await expect(openReport(new File([new Uint8Array([255])], 'damaged.json'))).rejects.toThrow('Could not read');
  for (const data of ['null', '[]', '{', '{}', 'false']) expect(() => readReport(data)).toThrow();
});

test('the text handoff includes the fixed categories and no notes, run IDs or individual timestamps', () => {
  const r = checked(fixture(5, { method: 'DXF folder', notes: 'Confidential drawing', rotation: 'Needed help' }));
  const text = summaryText(groupReports([r]), 1);
  expect(text).toContain('DXF folder · 1');
  expect(text).toContain('Needed help · 1');
  for (const item of [r.runId!, r.notes, '299999', 'Backplate.dxf']) expect(text).not.toContain(item);
});

test.describe('standalone reviewer', () => {
  test('submission problems and survey answers share a printed page without private notes', async ({ page, browserName }) => {
    await page.goto(new URL('../../target/workshop-review/REVIEW-REPORTS.html', import.meta.url).href);
    const { difficulty, method, rotation, sorting } = questions;
    const problems = Object.keys(issues) as (keyof typeof issues)[];
    const files = difficulty.choices.map((answer, i) => {
      const first: Attempt = problems[i]
        ? { checks: 1, problem: 'unverified file', issue: problems[i], elapsedMs: 8_000 } : match();
      const report = fixture(i + 1, {
        build: '12345678 + local changes', tasks: { first }, difficulty: answer, notes: 'Private note',
        method: method.choices[i % method.choices.length], rotation: rotation.choices[i % rotation.choices.length],
        sorting: sorting.choices[i % sorting.choices.length],
      });
      return { name: `survey-${i}.json`, mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(report)) };
    });
    await page.locator('input[type=file]').setInputFiles(files);
    await expect(page.getByRole('status')).toContainText(`${files.length} included`);
    await page.locator('summary').first().click();
    await page.emulateMedia({ media: 'print' });
    await expect(page.locator('.individual')).toBeHidden();
    const allAnswers = Object.values(questions).flatMap(q => q.choices);
    const columns = page.locator('.review-columns > div');
    await expect(columns.first().locator('.answers > div:visible')).toHaveCount(problems.length);
    await expect(columns.last().locator('.answers > div:visible')).toHaveCount(allAnswers.length);
    if (browserName === 'chromium') {
      for (const format of ['Letter', 'A4']) {
        const pdf = await page.pdf({ format });
        expect(pdf.toString('latin1').match(/\/Type\s*\/Page\b/g)).toHaveLength(1);
      }
    }
  });

  test('review a mixed batch, resolve conflicting saves, and share only the counts offline', async ({ page }) => {
    const unexpected: string[] = [];
    page.on('request', r => { if (!/^(file|data|blob):/.test(r.url())) unexpected.push(r.url()); });
    await page.goto(new URL('../../target/workshop-review/REVIEW-REPORTS.html', import.meta.url).href);
    const button = (name: string) => page.getByRole('button', { name, exact: true });
    const upload = async (...data: unknown[]) => {
      const [pick] = await Promise.all([page.waitForEvent('filechooser'), button('Choose reports').click()]);
      expect(pick.isMultiple()).toBe(true);
      await pick.setFiles(data.map((r, i) => ({
        name: `private-${i + 1}.json`, mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(r)),
      })));
    };
    const notes = 'Private note <img src="https://example.invalid/test.png">';
    const original = fixture(1, { notes, method: 'DXF folder', rotation: 'Yes, without help', sorting: 'Clear' });
    const retry: Attempt = { ...match(), checks: 2, firstCheck: { problem: 'unverified file', issue: 'project', elapsedMs: 60_000 } };
    const corrected = fixture(2, { tasks: { first: retry, revision: match('revision') }, difficulty: 'Downloading the cutting ZIP' });
    const practice = fixture(3, { session: 'practice', build: '76543210', runId: undefined });
    const prevented = await page.evaluate(json => {
      const dataTransfer = new DataTransfer();
      dataTransfer.items.add(new File([json], 'private-drop.json', { type: 'application/json' }));
      return ['dragover', 'drop'].map(type => !window.dispatchEvent(new DragEvent(type, { dataTransfer, cancelable: true })));
    }, JSON.stringify(original));
    expect(prevented).toEqual([true, true]);
    const status = page.getByRole('status');
    await expect(status).toContainText('1 included');
    await upload(corrected, original, practice, { ...original, decision: 'Target missed' });
    await expect(status).toHaveText('3 included · 1 duplicate · 0 conflicting saves · 1 rejected');
    await expect(page.getByText(/The saved decision disagrees/)).toBeVisible();
    const build = page.getByRole('region', { name: 'Build 01234567' });
    await expect(build.locator('.scores dd')).toHaveText(['2', '1', '1', '0']);
    await expect(build).toContainText('Editable project instead of cutting files');
    await expect(page.locator('.rehearsals')).toContainText('76543210');
    await expect(page.locator('.rehearsals')).toContainText('1 practice · 0 automated');
    await upload({ ...original, notes: 'Edited' });
    await expect(status).toContainText('2 conflicting saves');
    await expect(build.locator('.scores dd')).toHaveText(['1', '0', '1', '0']);
    await button('Remove report 6').click();
    await expect(status).toContainText('3 included');
    await page.locator('summary').first().click();
    await expect(page.locator('details[open] .note')).toContainText(notes);
    await expect(page.locator('details:not([open]) .note').first()).toBeHidden();
    await expect(page.locator('img')).toHaveCount(0);
    await page.setViewportSize({ width: 320, height: 700 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBe(0);
    await page.emulateMedia({ media: 'print' });
    await expect(page.locator('.individual')).toBeHidden();
    await expect(page.getByText(/The saved decision disagrees/)).toBeHidden();
    await page.emulateMedia({ media: 'screen' });
    const [saved] = await Promise.all([page.waitForEvent('download'), button('Save summary').click()]);
    expect(saved.suggestedFilename()).toBe('Nestbolt-trial-summary.txt');
    const text = readFileSync(await saved.path(), 'utf8');
    expect(text).toContain('Target met · 1');
    expect(text).toContain('Corrected after a retry · 1');
    expect(text).not.toMatch(/Private note|private-1|example.invalid|Edited/);
    await button('Clear all').click();
    await expect(button('Save summary')).toHaveCount(0);
    await expect(page.locator('details')).toHaveCount(0);
    expect(unexpected).toEqual([]);
  });
});
