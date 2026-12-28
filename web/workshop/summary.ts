import type { Report } from './read-report.js';
import { resultText } from './timing.js';

// Only compare reports produced by readReport, which normalises field order.
// If two saves from one run disagree, the reviewer decides which to remove.
export function groupReports(reports: Report[]) {
  const copies = new Map<number, number>(), conflicts = new Set<number>();
  const identical = new Map<string, number>(), ids = new Map<string, number>();
  reports.forEach((r, i) => {
    const key = JSON.stringify(r);
    const previous = identical.get(key);
    if (previous !== undefined) {
      copies.set(i, previous);
      return;
    }
    identical.set(key, i);
    if (!r.runId) return;
    const original = ids.get(r.runId);
    if (original !== undefined) {
      conflicts.add(original);
      conflicts.add(i);
    }
    ids.set(r.runId, i);
  });

  const builds = new Map<string, Report[]>();
  reports.forEach((report, i) => {
    if (copies.has(i) || conflicts.has(i)) return;
    const group = builds.get(report.build) ?? [];
    group.push(report);
    builds.set(report.build, group);
  });
  const operators = [...builds].filter(([, runs]) => runs.some(r => r.session === 'operator'));
  const rehearsals = [...builds].filter(([, runs]) => runs.every(r => r.session !== 'operator'));
  return { builds, copies, conflicts, operators, rehearsals };
}

function tally(values: string[]) {
  const counts = new Map<string, number>();
  for (const value of values) if (value) counts.set(value, (counts.get(value) ?? 0) + 1);
  return [...counts].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
}

export function summarise(runs: Report[]) {
  const operators = runs.filter(r => r.session === 'operator');
  const first = operators.map(r => r.tasks.first.firstCheck ?? r.tasks.first);
  const matched = first.filter(t => t.outcome?.differences === 0);
  const revisions = operators.flatMap(r => r.tasks.revision && r.tasks.revision.problem !== 'skipped' ? [r.tasks.revision] : []);
  const totals = {
    'Operator attempts': operators.length,
    'Target met': operators.filter(r => r.decision === 'Target met').length,
    'Target missed': operators.filter(r => r.decision === 'Target missed').length,
    'Timing unavailable': operators.filter(r => r.decision === 'Timing unavailable').length,
  };
  const problems = ['First submission problems', tally(first.filter(t => t.outcome?.differences !== 0).map(resultText))] as const;
  const observations = [
    ['First delay reported', tally(operators.map(r => r.difficulty))],
    ['Drawing import', tally(operators.map(r => r.method))],
    ['Rotate and undo', tally(operators.map(r => r.rotation))],
    ['Sorting list', tally(operators.map(r => r.sorting))],
  ] as const;
  const linked = matched.filter(t => t.outcome?.linked === true).length;
  const manual = matched.filter(t => t.outcome?.linked === false).length;
  const late = operators.filter(r => r.help === 'alone' && r.tasks.first.checks === 1
    && r.tasks.first.outcome?.differences === 0 && (r.tasks.first.elapsedMs ?? 0) >= 300_000).length;
  const measures = [
    ['Correct first ZIP', `${matched.length} of ${operators.length}`],
    ['Method for correct first ZIPs', `${linked} linked · ${manual} manual · ${matched.length - linked - manual} unknown`],
    ['Help needed', `${operators.filter(r => r.help === 'assisted').length} of ${operators.length}`],
    ['Missed only on time', String(late)],
    ['Corrected after a retry', String(operators.filter(r => r.tasks.first.checks > 1 && r.tasks.first.outcome?.differences === 0).length)],
    ['Correct additions on first submission', revisions.length
      ? `${revisions.filter(r => r.checks === 1 && r.outcome?.differences === 0).length} of ${revisions.length}` : 'No revisions attempted'],
  ];
  const practice = runs.filter(r => r.session === 'practice').length;
  const unscored = `Unscored · ${practice} practice · ${runs.length - operators.length - practice} automated`;
  return { totals, measures, problems, observations, unscored };
}

export function excluded({ copies, conflicts }: ReturnType<typeof groupReports>, rejected: number) {
  return `${copies.size} ${copies.size === 1 ? 'duplicate' : 'duplicates'} · ${conflicts.size} conflicting saves · ${rejected} rejected`;
}

// Only fixed labels, counts and validated build labels leave the review page.
export function summaryText(groups: ReturnType<typeof groupReports>, rejected: number) {
  const lines = ['Nestbolt workshop trial', '',
    'Goal · Correct first cutting ZIP in under five minutes without help.',
    'Only first-time operators count. Help and run type are self-reported.',
    `Excluded · ${excluded(groups, rejected)}`];
  for (const [build, runs] of groups.operators) {
    const { totals, measures, problems, observations, unscored } = summarise(runs);
    lines.push('', `Build ${build}`, unscored);
    if (build.includes('local')) lines.push('A local build label can cover different edits.');
    for (const [label, count] of [...Object.entries(totals), ...measures]) lines.push(`${label} · ${count}`);
    for (const [question, answers] of [problems, ...observations]) {
      if (answers.length) lines.push(question, ...answers.map(([label, count]) => `  ${label} · ${count}`));
    }
  }
  if (groups.rehearsals.length) {
    lines.push('', groups.operators.length ? 'Builds with rehearsals only' : 'No first-time operator reports.');
    for (const [build, runs] of groups.rehearsals) lines.push(`Build ${build} · ${summarise(runs).unscored}`);
  }
  return lines.join('\r\n') + '\r\n';
}
