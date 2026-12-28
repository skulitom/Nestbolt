import { render } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { CheckError, checkCuttingZip, MAX_BYTES } from './review.js';
import { drawings } from './sample.js';
import type { Stage } from './sample.js';
import { elapsed, explainGrade, grade, now, resultText, time } from './timing.js';
import type { Attempt, Help, Session, Start } from './timing.js';
import { fields, newRunId, questions, trialReport, type Answers, type Tasks } from './report.js';

const root = document.getElementById('trial')!;
const build = root.dataset.build ?? 'local build';
const stages: Stage[] = ['first', 'revision'];
const labels = { first: 'First order', revision: 'Revision', report: 'Results' };
type Trial = { page: 'first' } | { page: 'revision'; first: Attempt } | { page: 'report'; tasks: Tasks };

function Clock({ start }: { start: Start | null }) {
  const [ms, setMs] = useState(0);
  useEffect(() => {
    if (!start) return;
    const update = () => setMs(Math.max(0, Date.now() - start.wall));
    update();
    const id = setInterval(update, 250);
    return () => clearInterval(id);
  }, [start]);
  return <div class="clock" role="timer" aria-label="Elapsed time">{time(ms)}</div>;
}

function Ticket({ stage }: { stage: Stage }) {
  return <div class="ticket">
    <h2>{stage === 'first' ? 'Job folder' : 'Revision folder'}</h2>
    <p>{stage === 'first' ? <>20 DXF drawings and <b>order.csv</b></> : <>New totals in <b>revised-order.csv</b></>}</p>
    <dl>
      <div><dt>Sheet size</dt><dd>600 × 400 mm</dd></div>
      <div><dt>Margins</dt><dd>5 mm</dd></div>
      <div><dt>Part spacing</dt><dd>1 mm</dd></div>
      <div><dt>Edge spacing</dt><dd>1 mm</dd></div>
    </dl>
    <p class="small">Use millimetres and quarter turns. Keep the outlines separate.</p>
  </div>;
}

function Task({ stage, cut, finish }: {
  stage: Stage; cut?: string[]; finish: (attempt: Attempt, end: boolean) => void;
}) {
  const first = stage === 'first';
  const picker = useRef<HTMLInputElement>(null);
  const [start, setStart] = useState<Start | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [last, setLast] = useState<Attempt>();
  const [stopping, setStopping] = useState(false);
  const matched = last?.outcome?.differences === 0;

  async function check(file: File) {
    if (!start || busy || matched) return;
    const attempt: Attempt = { checks: (last?.checks ?? 0) + 1, elapsedMs: elapsed(start, file.lastModified, now()) };
    // Keep the original submission for review even if the operator fixes the job.
    if (last) attempt.firstCheck = last.firstCheck ?? {
      elapsedMs: last.elapsedMs, outcome: last.outcome, problem: last.problem, issue: last.issue,
    };
    setBusy(true);
    setError('');
    try {
      if (file.size > MAX_BYTES) throw new Error('Choose the original, unmodified ZIP for these sample drawings.');
      const checked = checkCuttingZip(new Uint8Array(await file.arrayBuffer()), stage, cut);
      attempt.outcome = checked;
      if (checked.differences) {
        setError(`${checked.differences} ${checked.differences === 1 ? 'design differs' : 'designs differ'} from the order. You can try again or finish and record what happened.`);
      }
    } catch (e) {
      attempt.problem = 'unverified file';
      if (e instanceof CheckError) attempt.issue = e.issue;
      setError(e instanceof Error && !(e instanceof RangeError || e instanceof TypeError)
        ? e.message : 'This ZIP could not be read. Choose an original Nestbolt cutting ZIP.');
    }
    setLast(attempt);
    setBusy(false);
  }

  return <div class="job">
    <div class="brief">
      <p class="eyebrow">Task {first ? '01' : '02'}</p>
      <h1>{first ? 'Prepare the first order' : 'Cut only the additions'}</h1>
      <p class="lead">{first ? <>Make one cutting ZIP for the order in the <b>Job</b> folder. Check the quantities before you download it. Keep the project open.</>
        : <>Assume every original sheet has been cut. Record that in the same job. The customer has sent new totals in the <b>Revision</b> folder. Prepare a cutting ZIP for just the extra pieces.</>}</p>
      <Ticket stage={stage} />
    </div>
    <section class="panel" aria-label="Trial clock">
      {matched ? <>
        <span class="flag">Verified against the DXFs</span>
        <h2>{first ? 'First order matches' : 'Additions match'}</h2>
        <p>{last.outcome!.pieces} pieces on {last.outcome!.sheets.length} {last.outcome!.sheets.length === 1 ? 'sheet' : 'sheets'}. All 20 designs checked.</p>
        <div class="clock">{last.elapsedMs === null ? '—' : time(last.elapsedMs)}</div>
        <p class="small">{last.elapsedMs === null ? 'The download time falls outside this attempt or the system clock changed. This time cannot be scored.' : 'Time to the verified download, minutes and seconds.'}</p>
        {last.firstCheck ? <p class="warning">Matched on check {last.checks}. First check · {resultText(last.firstCheck)}</p> : null}
        {first ? <p>Keep the original job open for the revision. You can also save and reopen the editable project.</p> : null}
        <button class="primary" onClick={() => finish(last, false)}>{first ? 'Continue to revision' : 'Record observations'} <span aria-hidden="true">→</span></button>
        {first ? <button class="quiet" onClick={() => finish(last, true)}>Finish without revision</button> : null}
      </> : <>
        <div class="eyebrow">{start ? 'In progress' : 'Ready when you are'}</div>
        <Clock start={start} />
        {start ? <>
          <p>{first ? 'Work in the Nestbolt tab.' : 'Return to the original Nestbolt tab.'} When you have downloaded the sheets, choose that ZIP here.</p>
          {first ? <a class="retry" href="./Nestbolt.html" target="_blank" rel="noopener">Open Nestbolt if the tab didn’t appear</a> : null}
          <input type="file" hidden ref={picker} accept=".zip" onChange={(e) => {
            const picked = e.currentTarget.files?.[0];
            e.currentTarget.value = '';
            if (picked) void check(picked);
          }} />
          <button class="primary" disabled={busy || stopping} onClick={() => picker.current?.click()}>{busy ? 'Checking…' : 'Check cutting ZIP'}</button>
          <p class="small">The clock uses the download time of the original ZIP on this PC. Finding the file adds no time.</p>
          {error ? <p class="warning" role="alert">{error}</p> : null}
          {stopping ? <div class="stop"><p>End the attempt without a verified ZIP?</p>
            <button onClick={() => setStopping(false)}>Keep going</button>
            <button onClick={() => finish(last ?? { checks: 0, elapsedMs: null, problem: 'stopped' }, true)}>End attempt</button>
          </div> : <button class="quiet" disabled={busy} onClick={() => setStopping(true)}>I couldn’t finish</button>}
        </> : <>
          <p>{first ? <>Aim for a correct first ZIP in <b>under five minutes</b>, without help. You can keep going after five minutes.</>
            : <>Start a separate timer for the revision. Continue in the Nestbolt tab you already have open.</>}</p>
          {first ? <a class="primary" href="./Nestbolt.html" target="_blank" rel="noopener"
            onClick={() => setStart(now())}>Start and open Nestbolt
            <svg aria-hidden="true" width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
              <path d="M4 14 14 4M5 4h9v9"/>
            </svg>
          </a>
            : <button class="primary" onClick={() => setStart(now())}>Start revision</button>}
          <p class="small">Keep this tab open. Come back with your original cutting ZIP. Reloading clears the trial.</p>
          {!first ? <button class="quiet" onClick={() => finish({ checks: 0, elapsedMs: null, problem: 'skipped' }, true)}>Skip to results</button> : null}
        </>}
      </>}
    </section>
  </div>;
}

function Results({ saved }: { saved: Tasks }) {
  const [runId] = useState(newRunId);
  const [session, setSession] = useState<Session>('');
  const [help, setHelp] = useState<Help>('');
  const [answers, setAnswers] = useState<Answers>({ difficulty: '', method: '', rotation: '', sorting: '' });
  const [notes, setNotes] = useState('');
  const decision = grade(saved.first, session, help);
  const complete = !!session && !!help;
  function download() {
    if (!session || !help) return;
    const report = trialReport({ build, runId, session, help, ...answers, notes, tasks: saved });
    const link = document.createElement('a');
    link.href = URL.createObjectURL(new Blob([JSON.stringify(report, null, 2) + '\n'], { type: 'application/json' }));
    link.download = 'Nestbolt-trial-result.json';
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 30_000);
  }

  return <section class="results">
    <div class="result-title"><h1>Trial results</h1><span class={decision === 'Target met' ? 'flag' : 'badge'} aria-live="polite">{decision}</span></div>
    <div class="summary">{stages.map((stage) => {
      const task = saved[stage], out = task?.outcome;
      return <div key={stage}>
        <h2>{labels[stage]}</h2><b>{task?.elapsedMs == null ? '—' : time(task.elapsedMs)}</b>
        <p>{task ? resultText(task) : 'Not attempted'}{task?.checks ? ` · ${task.checks} ${task.checks === 1 ? 'check' : 'checks'}` : ''}</p>
        {task?.firstCheck ? <p class="warning">First check{task.firstCheck.elapsedMs === null ? '' : ` at ${time(task.firstCheck.elapsedMs)}`} · {resultText(task.firstCheck)}</p> : null}
        {out?.linked !== undefined ? <small>{out.linked ? 'Order and sorting list checked' : 'Manual quantities · No linked order'}</small> : null}
      </div>;
    })}</div>
    <p class="small" role="status">{explainGrade(saved.first, session, help)}</p>
    <h2>Observations</h2>
    <div class="questions">
      <label>Who ran the trial? *
        <select value={session} onChange={(e) => setSession(e.currentTarget.value as Session)}>
          <option value="">Choose a run type</option>
          <option value="operator">Workshop operator · first attempt</option>
          <option value="practice">Practice or repeat attempt</option>
          <option value="automated">Automated check</option>
        </select>
      </label>
      <label>Was help needed on the first job? *
        <select value={help} onChange={(e) => setHelp(e.currentTarget.value as Help)}>
          <option value="">Choose an answer</option>
          <option value="alone">No help</option>
          <option value="assisted">Needed help</option>
        </select>
      </label>
      {fields.map(key => <label key={key}>{questions[key].label}
        <select value={answers[key]} onChange={e => setAnswers({ ...answers, [key]: e.currentTarget.value })}>
          <option value="">{questions[key].empty}</option>
          {questions[key].choices.map(choice => <option key={choice}>{choice}</option>)}
        </select>
        {key === 'rotation' ? <small>Try this on an uncut piece after timing. Leave cut sheets alone.</small> : null}
      </label>)}
      <label class="notes">What slowed you down?
        <textarea rows={2} maxLength={600} placeholder="Optional. Leave out names, paths and customer details." value={notes} onInput={(e) => setNotes(e.currentTarget.value)} />
      </label>
    </div>
    {saved.first?.outcome ? <details>
      <summary>Compare counts by design</summary>
      <table><thead><tr><th>Drawing</th><th>First / due</th><th>Extra / due</th></tr></thead>
        <tbody>{drawings.map((d, i) => <tr key={d.name}><td>{d.name}</td>{stages.map((stage) => {
          const got = saved[stage]?.outcome?.counts[i];
          return <td key={stage} class={got !== undefined && got !== d[stage] ? 'wrong' : ''}>{got ?? '–'} / {d[stage]}</td>;
        })}</tr>)}</tbody>
      </table>
    </details> : null}
    <div class="save">
      <p class="small">{complete ? 'The report includes timings, sample counts, your answers and a random trial ID to spot duplicate saves. Share only the JSON file if you choose.' : 'Choose both required answers (*) to save a local report.'}</p>
      <button disabled={!complete} class="primary" onClick={download}>Save trial report</button>
    </div>
  </section>;
}

function Workshop() {
  const [trial, setTrial] = useState<Trial>({ page: 'first' });
  const { page } = trial;
  useEffect(() => {
    window.scrollTo(0, 0);
    document.title = labels[page] + ' · Nestbolt trial';
  }, [page]);
  return <>
    <header>
      <div class="brand">
        <svg width="32" height="32" viewBox="0 0 32 32" fill="currentColor" aria-hidden="true">
          <path d="M2 2h19v8H10v11H2zM30 30H11v-8h11V11h8z"/><rect x="12" y="12" width="8" height="8" rx="1"/>
        </svg>
        Nestbolt <span>Workshop trial</span>
      </div>
      <span class="offline">Offline · Dry run</span>
    </header>
    <main>
      <ol>{[...stages, 'report' as const].map((step, i) => <li key={step} aria-current={page === step ? 'step' : undefined}>
        <span>{i + 1}</span>{labels[step]}
      </li>)}</ol>
      {trial.page === 'report' ? <Results saved={trial.tasks} /> : <Task key={page} stage={trial.page}
        cut={trial.page === 'revision' ? trial.first.outcome?.sheets : undefined} finish={(attempt, end) => {
        if (trial.page === 'revision') setTrial({ page: 'report', tasks: { first: trial.first, revision: attempt } });
        else if (end) setTrial({ page: 'report', tasks: { first: attempt } });
        else setTrial({ page: 'revision', first: attempt });
      }} />}
    </main>
    <footer><p>Sample drawings only. Keep the machine disconnected. All checks run on this computer.</p>
      <span>Preview {build}</span></footer>
  </>;
}

render(<Workshop />, root);
