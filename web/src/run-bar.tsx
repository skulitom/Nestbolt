import { useEffect, useRef } from 'preact/hooks';
import { cuttingOf } from './cutting-options';
import { EngineNote } from './engine-note';
import { FailureBox } from './failure-box';
import { isCountSearch } from './fill-count';
import { rollSoFar } from './rolls';
import type { AppState } from './use-app';
import type { Drawings } from './use-drawings';
import type { Search } from './use-search';

/** Always in view: what went wrong, the button that starts the search, and how far the search is. */
export function RunBar({ app, search, drawings }: { app: AppState; search: Search; drawings: Drawings }) {
  const { job, unit, change, update, busy, problem, error, keeping, totalCopies, inMm } = app;
  const { library, request } = job;
  const { run, stop, live, usable, progress, runSeconds } = search;
  const errorBox = useRef<HTMLDivElement>(null);
  useEffect(() => { if (problem) errorBox.current?.scrollIntoView({ block: 'nearest' }); }, [problem]);
  const countSearch = isCountSearch(request, keeping);
  const { commonValid, leadValid } = cuttingOf(request, library);
  const rolled = library && live ? rollSoFar(job, library, live.layout, unit) : null;
  const canRun = !!library && request.parts.some((p) => p.quantity > 0) && request.sheets.length > 0 && !busy && commonValid && leadValid;
  return (
    <>
      {totalCopies >= 1000 && !request.quick_start && !countSearch ? (
        <p class="hint large-job-hint">
          Large job ({totalCopies.toLocaleString()} parts): enable Quick initial layout for a faster first layout.{' '}
          <button type="button" onClick={() => update({ quick_start: true })}>Enable Quick initial layout</button>
        </p>
      ) : null}
      <div class="run-bar">
        <FailureBox app={app} drawings={drawings} />
        {error ? <div class="error-box" ref={errorBox}>
          <p class="error" role="alert">{error}</p>
          {inMm(error) ? <EngineNote /> : null}
          {!request.quick_start && !countSearch && /allow more time|within \d+/i.test(error) ? (
            <button type="button" disabled={!!busy} onClick={() => {
              const by = {};
              change((j) => ({ ...j, request: { ...j.request, quick_start: true } }), by);
              void run(by);
            }}>Retry with Quick initial layout</button>
          ) : null}
        </div> : null}
        <div class="run">
          {busy === 'Nesting…' ? (
            <>
              <progress max={runSeconds} value={progress.elapsed} aria-label="Search progress" />
              <span>{progress.best !== null && !live?.missing ? `best ${rolled ?? `${progress.best.toFixed(3)} sheets`}` : 'searching…'}</span>
              <button onClick={stop}>{usable ? 'Stop and use this layout' : 'Cancel'}</button>
            </>
          ) : <>
            <button class="primary" disabled={!canRun} onClick={() => run()}>Nest</button>
            {keeping ? <span class="hint keep-note">{keeping} locked piece{keeping === 1 ? ' stays' : 's stay'} in place.</span> : null}
          </>}
        </div>
      </div>
    </>
  );
}
