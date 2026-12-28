import { render } from 'preact';
import { useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { Brand } from './brand.js';
import { openReport, type Report } from './read-report.js';
import { fields, questions } from './report.js';
import { drawings, type Stage } from './sample.js';
import { excluded, groupReports, summarise, summaryText } from './summary.js';
import { explainGrade, resultText, time, type Attempt, type Submission } from './timing.js';

type Loaded = { id: number; name: string; report: Report };
type Rejected = { id: number; name: string; error: string };
const sessions = { operator: 'First-time operator', practice: 'Practice', automated: 'Automated' };

function SubmissionLine({ check, stage, label }: { check: Submission; stage: Stage; label: string }) {
  const { outcome, elapsedMs } = check;
  return <div class="submission">
    <p><b>{label}</b> · {resultText(check)}{elapsedMs === null ? '' : ` · ${time(elapsedMs)}`}</p>
    {outcome && !outcome.differences ? <p class="small">{outcome.linked === undefined ? 'Order method not recorded'
      : outcome.linked ? 'Linked order and sorting list checked' : 'Manual quantities'}</p> : null}
    {outcome?.differences ? <ul>{drawings.map((d, i) => d[stage] !== outcome.counts[i] ?
      <li key={d.name}>{d.name} · {outcome.counts[i]} found, {d[stage]} due</li> : null)}</ul> : null}
  </div>;
}

function TaskDetail({ task, stage }: { task: Attempt; stage: Stage }) {
  return <section>
    <h3>{stage === 'first' ? 'Original order' : 'Revision'}</h3>
    {task.firstCheck ? <SubmissionLine check={task.firstCheck} stage={stage} label="First ZIP" /> : null}
    <SubmissionLine check={task} stage={stage} label={task.checks ? `Check ${task.checks}` : 'No ZIP'} />
  </section>;
}

function ReportDetail({ report: r }: { report: Report }) {
  return <div class="detail">
    <p>{sessions[r.session]} · {r.help === 'alone' ? 'No help' : 'Assisted'} · {r.decision}</p>
    <p>{explainGrade(r.tasks.first, r.session, r.help)}</p>
    <div class="tasks">
      <TaskDetail stage="first" task={r.tasks.first} />
      {r.tasks.revision ? <TaskDetail stage="revision" task={r.tasks.revision} /> : null}
    </div>
    {fields.map(k => r[k] ? <p key={k}><b>{questions[k].label}</b> {r[k]}</p> : null)}
    {r.notes ? <p class="note"><b>Private note</b> · {r.notes}</p> : null}
  </div>;
}

function counts([label, entries]: readonly [string, [string, number][]]) {
  return entries.length ? <div class="answers" key={label}><h4>{label}</h4>
    {entries.map(([name, count]) => <div key={name}>{name}<b>{count}</b></div>)}</div> : null;
}

function BuildResults({ build, runs }: { build: string; runs: Report[] }) {
  const { totals, measures, problems, observations, unscored } = summarise(runs);
  const answered = observations.filter(([, answers]) => answers.length);
  return <section class="build" aria-label={`Build ${build}`}>
    <div class="build-title"><h2>Build <code>{build}</code></h2>
      {runs.length > totals['Operator attempts'] ? <span class="badge">{unscored}</span> : null}</div>
    {build.includes('local') ? <p class="small">A local build label can cover different edits. Compare only reports from the same kit.</p> : null}
    <dl class="scores">{Object.entries(totals).map(([label, count]) =>
      <div key={label}><dt>{label}</dt><dd>{count}</dd></div>)}</dl>
    <div class="review-columns">
      <div><h3>Operator outcomes</h3>
        <dl class="measures">{measures.map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}</dl>
        {counts(problems)}
      </div>
      <div><h3>Operator feedback</h3>
        {answered.length ? answered.map(counts)
          : <p class="small">No optional answers were recorded.</p>}
      </div>
    </div>
  </section>;
}

function download(text: string) {
  const link = document.createElement('a');
  link.href = URL.createObjectURL(new Blob([text], { type: 'text/plain;charset=utf-8' }));
  link.download = 'Nestbolt-trial-summary.txt';
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 30_000);
}

function Review() {
  const picker = useRef<HTMLInputElement>(null);
  const serial = useRef(0);
  const [files, setFiles] = useState<(Loaded | Rejected)[]>([]);
  const [busy, setBusy] = useState(false);
  const valid = useMemo(() => files.filter((f): f is Loaded => 'report' in f), [files]);
  const invalid = files.filter((f): f is Rejected => 'error' in f);
  const groups = useMemo(() => groupReports(valid.map(f => f.report)), [valid]);
  const { copies, conflicts, builds } = groups;
  async function add(inputs: File[]) {
    if (busy || !inputs.length) return;
    setBusy(true);
    const rows: (Loaded | Rejected)[] = [];
    for (const file of inputs) {
      const id = ++serial.current, name = file.name;
      try { rows.push({ id, name, report: await openReport(file) }); }
      catch (error) { rows.push({ id, name, error: error instanceof Error ? error.message : 'Unreadable file.' }); }
    }
    setFiles(previous => [...previous, ...rows]);
    setBusy(false);
  }
  useLayoutEffect(() => {
    const over = (e: DragEvent) => { if (e.dataTransfer?.types.includes('Files')) e.preventDefault(); };
    const drop = (e: DragEvent) => {
      if (!e.dataTransfer?.files.length) return;
      e.preventDefault();
      void add([...e.dataTransfer.files]);
    };
    window.addEventListener('dragover', over);
    window.addEventListener('drop', drop);
    return () => {
      window.removeEventListener('dragover', over);
      window.removeEventListener('drop', drop);
    };
  }, [busy]);
  const remove = (id: number) => <button class="quiet" type="button" disabled={busy} aria-label={`Remove report ${id}`}
    onClick={() => setFiles(current => current.filter(f => f.id !== id))}>Remove</button>;

  return <>
    <header><Brand title="Workshop trial" /><span class="offline">Offline · Local review</span></header>
    <main class="review">
      <h1>Workshop reports</h1>
      <p class="lead">Can a first-time operator prepare the correct cutting ZIP in under five minutes without help?</p>
      <div class="review-pick">
        <div><b>Drop one or more trial reports here</b>
          <p class="small">Use the Nestbolt-trial-result.json files saved at the end of each attempt.</p></div>
        <input ref={picker} type="file" accept=".json" multiple hidden onChange={e => {
          void add([...e.currentTarget.files ?? []]);
          e.currentTarget.value = '';
        }} />
        <button type="button" class="primary" disabled={busy} onClick={() => picker.current?.click()}>
          {busy ? 'Reading…' : 'Choose reports'}
        </button>
      </div>
      <p class="small">This page checks the reported counts and recalculates the decision. Run type and help are self-reported.
        It cannot verify who ran the trial or inspect the original cutting files.</p>
      {files.length ? <>
        <div class="review-actions">
          <p role="status">{valid.length - copies.size - conflicts.size} included · {excluded(groups, invalid.length)}</p>
          <button type="button" disabled={busy} onClick={() => { setFiles([]); serial.current = 0; }}>Clear all</button>
        </div>
        {conflicts.size ? <p role="alert" class="warning">Different saves of the same trial are excluded. Open them below and remove the unwanted versions to include one.</p> : null}
        {invalid.map(({ id, name, error }) => <div class="file-row warning" key={id}><p>#{id} · {name} · {error}</p>{remove(id)}</div>)}
        {groups.operators.map(([build, runs]) => <BuildResults key={build} build={build} runs={runs} />)}
        {groups.rehearsals.length ? <section class="build rehearsals">
          <h2>{groups.operators.length ? 'Builds with rehearsals only' : 'No first-time operator reports'}</h2>
          <p class="small">Practice and automated runs stay out of the five-minute result.</p>
          {groups.rehearsals.map(([build, runs]) =>
            <div class="build-title" key={build}><code>{build}</code><span>{summarise(runs).unscored}</span></div>)}
        </section> : null}
        {builds.size ? <div class="save">
          <p class="small">The text summary includes counts by build. It leaves out filenames, trial IDs, individual times and free-text notes.</p>
          <button type="button" disabled={busy} onClick={() => download(summaryText(groups, invalid.length))}>Save summary</button>
        </div> : null}
        {valid.length ? <section class="individual"><h2>Individual reports</h2>
          <p class="small">Expand a report to see the first submission and any later correction. Removing a report leaves the original file untouched.</p>
          {valid.some(f => !f.report.runId) ? <p class="small">Older reports have no trial ID. Only identical copies can be recognised.</p> : null}
          {valid.map(({ id, name, report }, i) => {
            const original = copies.get(i);
            const status = original !== undefined ? `Duplicate of #${valid[original].id}` : conflicts.has(i) ? 'Conflicting save' : report.decision;
            return <div class="file-row" key={id}>
              <details><summary>#{id} · {name} · {report.build} · {status}</summary><ReportDetail report={report} /></details>
              {remove(id)}
            </div>;
          })}
        </section> : null}
      </> : null}
    </main>
    <footer>Reports stay in this tab. Close it to clear the review.</footer>
  </>;
}

render(<Review />, document.getElementById('trial')!);
