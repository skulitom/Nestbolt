import { SheetCanvas } from './canvas';
import { keptLayout, keysOn } from './edit';
import { fitsNoSheet } from './fit';
import { PartThumb, SheetPreview } from './preview';
import { partGeometry } from './types';
import type { Layout, Library, RequestSheet } from './types';
import type { AppState } from './use-app';
import type { Search } from './use-search';

/** Until the first layout arrives: the sheet's own shape, shimmering, and what is happening. */
export function Pending(props: { sheet: RequestSheet; label: string }) {
  const { width_mm: w, height_mm: h } = props.sheet;
  return (
    <div class="pending" role="status">
      <p class="hint">{props.label}</p>
      <div class="frame">
        <div class="skeleton sheet-skeleton" aria-hidden="true"
          style={{ aspectRatio: `${w} / ${h}`, width: `min(100%, calc(var(--fit-h) * ${w / h}))` }} />
      </div>
    </div>
  );
}

/** The job without what these files gave it: parts of a drawing that no longer opens must not be nested. */

/** The best layout so far. */
export function LiveLayout({ app, live, library }: { app: AppState; live: NonNullable<Search['live']>; library: Library }) {
  const { job: { request } } = app;
  return (
    <div class="live" aria-live="off">
      <p class="hint">{live.missing ? `${live.layout.placements.length} of ${live.layout.placements.length + live.missing} parts placed so far. The layout can be used once every part has a place.`
        : `Best layout so far (${live.material.toFixed(3)} sheets), updated while the search runs.`}</p>
      <div class="sheets">
        {live.layout.sheets.map((s) => (
          <figure key={s.id}><SheetCanvas library={library} request={request} layout={live.layout} sheet={s.id} /></figure>
        ))}
      </div>
    </div>
  );
}

/** The parts as they were read, to look at before the first nest. */
export function ReadyParts({ app }: { app: AppState }) {
  const { job: { request }, colors, partText, part, totalCopies, tooLarge } = app;
  return (
    <div class="ready">
      <p>{totalCopies.toLocaleString()} part{totalCopies === 1 ? '' : 's'} ready. Check {request.parts.length === 1 ? 'its size' : 'their sizes'}, then press <strong>Nest</strong>.</p>
      <ul>
        {request.parts.slice(0, 24).map((p) => {
          const lp = part(p.id);
          return lp ? <li key={p.id}>
            <PartThumb polygons={partGeometry(lp)} color={colors.get(p.id) ?? '#888'} part={lp} />
            <small>{partText(lp)}{p.quantity > 1 ? ` · ${p.quantity}×` : ''}</small>
            {fitsNoSheet(lp, p, request.sheets) ? <small class="too-large">{tooLarge}</small> : null}
          </li> : null;
        })}
      </ul>
      {request.parts.length > 24 ? <p class="hint">and {request.parts.length - 24} more designs</p> : null}
    </div>
  );
}

/** Locked parts of a layout that was set aside: the next nest builds around them. */
export function KeptParts({ app, kept, library }: { app: AppState; kept: Layout; library: Library }) {
  const { job: { request, locked, cut }, set, unit } = app;
  return (
    <div class="kept">
      <p class="hint">{kept.placements.length} locked part{kept.placements.length === 1 ? ' is' : 's are'} kept in place. Press Nest to place the remaining parts around {kept.placements.length === 1 ? 'it' : 'them'}.</p>
      {kept.sheets.every((s) => cut.has(s.id)) ? null : <div class="edit-actions"><button type="button" onClick={() => {
        const done = keptLayout(kept, new Set(keysOn(kept, cut)));
        set({ kept: done.placements.length ? done : null, locked: new Set(keysOn(kept, cut)) });
      }}>Unlock all</button></div>}
      <div class="sheets">
        {kept.sheets.map((s) => (
          <figure key={s.id}>
            <SheetPreview library={library} request={request} layout={kept} sheet={s.id} unit={unit} edit={{ selected: null, locked, bad: new Set() }} />
            <figcaption>{s.id}{cut.has(s.id) ? ' · already cut' : ''}</figcaption>
          </figure>
        ))}
      </div>
    </div>
  );
}
