import { useRef } from 'preact/hooks';
import { when } from './project-state';
import { SheetPicture } from './sheet-picture';
import { spotsIn, spotsText } from './sheet-sizes';
import { stillThere } from './shelf';
import { sizeText } from './units';
import { emptyBox } from './use-app';
import type { AppState } from './use-app';
import { nameOnShelf } from './use-shelf';
import type { Shelf } from './use-shelf';

/** The leftovers that this browser keeps, to use in the job. */
export function ShelfPanel({ app, shelf }: { app: AppState; shelf: Shelf }) {
  const { unit, busy, guarded } = app;
  const { there, inJob, take, remove, save, open } = shelf;
  const file = useRef<HTMLInputElement>(null);
  return (
    <div class="shelf" role="region" aria-label="Leftovers">
      {there.length ? <ul>{there.map((l) => {
        const [n, spots] = [stillThere(l), spotsIn(l.sheet)];
        return <li key={l.id}>
          <SheetPicture sheet={l.sheet} />
          <div>
            <strong>{nameOnShelf(l)}</strong>
            <small>{[sizeText(l.sheet.width_mm, l.sheet.height_mm, unit), spots ? spotsText(spots) : '', n > 1 ? `${n} of them` : '', `kept ${when(Date.parse(l.date))}`].filter(Boolean).join(', ')}</small>
          </div>
          {inJob.has(l.id) ? <small>In this job</small> : <button type="button" disabled={!!busy} aria-label={`Use ${nameOnShelf(l)}`} onClick={() => take(l)}>Use</button>}
          <button type="button" class="icon" aria-label={`Take ${nameOnShelf(l)} off the shelf`} onClick={guarded(() => remove(l))}>×</button>
        </li>;
      })}</ul> : <p class="hint">Nothing is here yet. Keep what is left of a sheet with “Keep the rest” under a layout, or load the outline of a leftover for a sheet size and keep that.</p>}
      <div class="shelf-files">
        {there.length ? <button type="button" onClick={save}>Save to a file</button> : null}
        <button type="button" onClick={() => file.current?.click()}>Read from a file…</button>
        <input ref={file} hidden type="file" accept=".json" aria-label="File of leftovers" onClick={emptyBox}
          onChange={(e) => { const [chosen] = e.currentTarget.files ?? []; if (chosen) guarded(() => open(chosen))(); }} />
      </div>
    </div>
  );
}
