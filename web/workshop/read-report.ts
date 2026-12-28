import { fields, questions, trialReport, type Run } from './report.js';
import { issues } from './review.js';
import { drawings, type Stage } from './sample.js';
import type { Attempt, Submission } from './timing.js';

export type Report = ReturnType<typeof trialReport>;
export const maxReportBytes = 64 * 1024;

function requireField(ok: unknown, message: string): asserts ok {
  if (!ok) throw new Error(message);
}

// Rebuild the result from the twenty counts. The review page has no access
// to the original files, so this checks consistency, not independent origin.
function readCheck(check: Submission, stage: Stage, cut: string[], legacy: boolean): Submission {
  const invalid = 'Incomplete ZIP check.';
  requireField(check && typeof check === 'object', invalid);
  const { elapsedMs, problem, issue, outcome } = check;
  requireField(elapsedMs === null || (Number.isSafeInteger(elapsedMs) && elapsedMs > 0), 'Invalid download time.');
  if (problem === 'unverified file') {
    requireField(outcome === undefined && (issue === undefined ||
      (typeof issue === 'string' && Object.hasOwn(issues, issue))), invalid);
    return { elapsedMs, problem, issue };
  }
  requireField(problem === undefined && issue === undefined && outcome, invalid);
  const { counts, sheets, linked } = outcome;
  requireField(Array.isArray(sheets) && sheets.length > 0 && sheets.length <= 55
    && new Set(sheets).size === sheets.length && sheets.every(id => typeof id === 'string'
      && /^sheet-(0|[1-9]\d{0,15})$/.test(id) && !cut.includes(id)), 'Invalid or repeated sheet number.');
  requireField(Array.isArray(counts) && counts.length === drawings.length &&
    counts.every(n => Number.isSafeInteger(n) && n >= 0), 'Invalid design counts.');
  const pieces = counts.reduce((n, count) => n + count, 0);
  const differences = drawings.filter((d, i) => counts[i] !== d[stage]).length;
  requireField(pieces >= sheets.length && pieces <= 55 * sheets.length && outcome.pieces === pieces
    && outcome.differences === differences && (differences || legacy ? linked === undefined : typeof linked === 'boolean'),
    'The ZIP result disagrees with its design counts.');
  return { elapsedMs, outcome: { counts, sheets, differences, pieces, linked } };
}

function readTask(task: Attempt, stage: Stage, legacy: boolean, cut: string[] = []): Attempt {
  const invalid = 'Invalid attempt history.';
  requireField(task && Number.isSafeInteger(task.checks) && task.checks >= 0, invalid);
  const { checks, problem, firstCheck } = task;
  if (!checks) {
    requireField((problem === 'stopped' || (problem === 'skipped' && stage === 'revision'))
      && task.elapsedMs === null && !task.outcome && !task.issue && !firstCheck, invalid);
    return { checks, elapsedMs: null, problem };
  }
  const result = readCheck(task, stage, cut, legacy);
  if (checks === 1) {
    requireField(firstCheck === undefined, invalid);
    return { checks, ...result };
  }
  requireField(firstCheck, invalid);
  const original = readCheck(firstCheck, stage, cut, legacy);
  requireField(original.outcome?.differences !== 0, 'A successful first check cannot have a retry.');
  return { checks, ...result, firstCheck: original };
}

export function readReport(text: string): Report {
  let raw: Report;
  try { raw = JSON.parse(text); }
  catch { throw new Error('Choose the original trial JSON file.'); }
  requireField(raw?.format === 'nestbolt-workshop-1', 'Unrecognised trial report.');
  const { build, session, help, notes, runId, tasks, sample } = raw;
  requireField(typeof build === 'string' && /^(?:[0-9a-f]{8,40}(?: \+ local changes)?|v\d{1,4}\.\d{1,4}\.\d{1,4}|local build)$/.test(build),
    'Unrecognised build label.');
  requireField(runId === undefined || (typeof runId === 'string' && /^[a-f0-9]{32}$/.test(runId)), 'Invalid trial ID.');
  requireField(Array.isArray(sample) && sample.length === drawings.length && drawings.every((d, i) =>
    sample[i]?.name === d.name && sample[i].first === d.first && sample[i].revision === d.revision),
    'The sample order is different from this trial.');
  requireField(['operator', 'practice', 'automated'].includes(session) && ['alone', 'assisted'].includes(help)
    && typeof notes === 'string' && notes.length <= 600, 'Incomplete trial answers.');
  // Older kits have no run ID or structured answer for the first delay.
  const answers = { method: raw.method, rotation: raw.rotation, sorting: raw.sorting,
    difficulty: raw.difficulty === undefined ? '' : raw.difficulty };
  for (const key of fields) {
    requireField(answers[key] === '' || questions[key].choices.includes(answers[key]), 'Unrecognised trial answer.');
  }
  // Early development kits predate the check against both CSV files.
  const legacy = !runId && raw.elapsedSource === 'Original local download time minus task start. Null means unverified.';
  const first = readTask(tasks?.first, 'first', legacy);
  const run: Run = { build, runId, session, help, ...answers, notes, tasks: { first } };
  if (tasks.revision !== undefined) {
    requireField(first.outcome?.differences === 0, 'A revision requires a matching first order.');
    run.tasks.revision = readTask(tasks.revision, 'revision', legacy, first.outcome.sheets);
  }
  const checked = trialReport(run);
  if (legacy) checked.elapsedSource = raw.elapsedSource;
  requireField(checked.target === raw.target && checked.elapsedSource === raw.elapsedSource,
    'The timing rule is different from this trial.');
  requireField(checked.decision === raw.decision, 'The saved decision disagrees with the first attempt.');
  return checked;
}

export async function openReport(file: File) {
  if (file.size > maxReportBytes) throw new Error('Too large for a trial report. Choose a JSON file under 64 KB.');
  let text: string;
  try { text = new TextDecoder('utf-8', { fatal: true }).decode(await file.arrayBuffer()); }
  catch { throw new Error('Could not read this file. Choose the original trial JSON.'); }
  return readReport(text);
}
