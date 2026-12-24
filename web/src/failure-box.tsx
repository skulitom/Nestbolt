import { useEffect, useRef } from 'preact/hooks';
import { EngineNote } from './engine-note';
import { gapForAll, plainReason } from './import-failures';
import { withUnit } from './units';
import type { AppState } from './use-app';
import type { Drawings } from './use-drawings';

/** The files that could not be opened, and why. */
export function FailureBox({ app, drawings }: { app: AppState; drawings: Drawings }) {
  const { job, set, unit, busy, inMm } = app;
  const { request, failures, files: lastFiles } = job;
  const { importDrawings } = drawings;
  const failureBox = useRef<HTMLDivElement>(null);
  useEffect(() => { if (failures.length) failureBox.current?.scrollIntoView({ block: 'nearest' }); }, [failures]);
  if (!failures.length) return null;
  return (
    <div class="error-box" role="alert" ref={failureBox}>
      {failures.map((f) => <div key={f.file} class="error"><strong>{f.file} was not opened.</strong> {plainReason(f, unit)}
        <details><summary>Details</summary>{f.message}{inMm(f.message) ? <EngineNote /> : null}</details></div>)}
      <div class="choices">
        {gapForAll(failures) && lastFiles.length ? <button type="button" disabled={!!busy}
          onClick={() => importDrawings({ closeGaps: true, gapLimit: gapForAll(failures)! })}>Close gaps up to {withUnit(gapForAll(failures)!, unit)} and import again</button> : null}
        {request.parts.length ? <button type="button" onClick={() => set({ failures: [] })}>Leave {failures.length > 1 ? 'them' : 'it'} out</button> : null}
      </div>
    </div>
  );
}
