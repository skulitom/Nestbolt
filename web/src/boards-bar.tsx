import { usedSheets } from './edit';
import { join, switchBoard } from './job';
import type { AppState } from './use-app';
import type { Editing } from './use-editing';

/** A tab for each board of the job, such as 18 mm and 6 mm. */
export function BoardsBar({ app, checking }: { app: AppState } & Pick<Editing, 'checking'>) {
  const { job, change, busy, setError } = app;
  const { board, boards } = job;
  if (!board) return null;
  return (
    <div class="boards" role="group" aria-label="Boards">
      {[{ ...board, result: job.result }, ...boards].sort((a, b) => a.at - b.at).map((b) => {
        const n = b.result?.validation.valid ? usedSheets(b.result.layout).sheets.length : 0;
        return <button key={b.label} type="button" aria-pressed={b.label === board.label} disabled={!!busy || checking}
          onClick={() => { const next = boards.find((o) => o.label === b.label); if (next) { setError(null); change((j) => switchBoard(j, next)); } }}>
          {b.label}<small>{n ? `${n} ${n === 1 ? 'sheet' : 'sheets'}` : 'not nested yet'}</small></button>;
      })}
      <p class="hint">Each board has its own parts, sheets, settings and result. <button type="button" class="link" disabled={!!busy || checking} onClick={() => { setError(null); change(join); }}>Put all parts together again</button></p>
    </div>
  );
}
