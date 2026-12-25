import { SheetCanvas } from './canvas';
import { keptLayout, keysOn } from './edit';
import { fitsNoSheet } from './fit';
import { PartThumb, SheetPreview } from './preview';
import { cutToLength, piecesSoFar, rollSoFar } from './rolls';
import { columnWidth, SheetFigure } from './sheet-figure';
import { SheetRest } from './sheet-leftover';
import { keptNumber, sheetNumber, stockOf, toCutFirst } from './sheets';
import { partGeometry } from './types';
import type { Layout, Library, RequestSheet } from './types';
import type { AppState } from './use-app';
import type { Search } from './use-search';
import type { Shelf } from './use-shelf';

const NONE: ReadonlySet<string> = new Set();

/** Until the first layout arrives: the sheet's own shape, shimmering, and what is happening. */
export function Pending(props: { sheet: RequestSheet; label: string }) {
  const { width_mm: w, height_mm, roll } = props.sheet;
  // Nobody knows yet how much of a roll it takes.
  const h = roll ? Math.min(height_mm, 2 * w) : height_mm;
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

/** The best layout so far. */
export function LiveLayout({ app, live, library }: { app: AppState; live: NonNullable<Search['live']>; library: Library }) {
  const { job, unit } = app;
  const { layout } = live;
  const request = cutToLength(job, layout, piecesSoFar(job, library, layout), unit);
  const length = rollSoFar(job, library, layout, unit);
  return (
    <div class="live" aria-live="off">
      <p class="hint">{live.missing ? `${layout.placements.length} of ${layout.placements.length + live.missing} pieces placed so far. The layout can be used once every piece has a place.`
        : `Best layout so far (${length ? `${length} of the roll` : `${live.material.toFixed(3)} sheets`}), updated while the search runs.`}</p>
      <div class="sheets" style={{ '--column': columnWidth(request, layout) }}>
        {layout.sheets.map((s) => (
          <SheetFigure key={s.id} request={request} layout={layout} sheet={s.id} unit={unit} among={layout.sheets.length} fixed
            picture={<SheetCanvas library={library} request={request} layout={layout} sheet={s.id} number={sheetNumber(layout, s.id)} stock={stockOf(request, layout, s.id)} />} />
        ))}
      </div>
    </div>
  );
}

/** The parts that will be cut as they were read, to look at before the first nest. */
export function ReadyParts({ app }: { app: AppState }) {
  const { job: { request }, colors, partText, part, label, totalCopies, tooLarge } = app;
  const parts = request.parts.filter((p) => p.quantity);
  const out = request.parts.length - parts.length;
  if (!parts.length) return <div class="ready"><p>Nothing to cut yet: every part has the quantity 0. Type how many you need in the Qty column under Parts.</p></div>;
  return (
    <div class="ready">
      <p>{totalCopies > parts.length ? `${totalCopies.toLocaleString('en')} pieces of ` : ''}{parts.length.toLocaleString('en')} part{parts.length === 1 ? '' : 's'} ready.
        {' '}Check {parts.length === 1 ? 'its size' : 'their sizes'}, then press <strong>Nest</strong>.</p>
      <ul>
        {parts.slice(0, 24).map((p) => {
          const lp = part(p.id);
          return lp ? <li key={p.id}>
            <PartThumb polygons={partGeometry(lp)} color={colors.get(p.id) ?? '#888'} part={lp} />
            <span>{label(p.id)}</span>
            <small>{partText(lp)}{p.quantity > 1 ? ` · ${p.quantity}×` : ''}</small>
            {fitsNoSheet(lp, p, request.sheets) ? <small class="too-large">{tooLarge}</small> : null}
          </li> : null;
        })}
      </ul>
      {parts.length > 24 ? <p class="hint">and {parts.length - 24} more parts</p> : null}
      {out ? <p class="hint">{out === 1 ? 'One part has the quantity 0 and is not cut.' : `${out} parts have the quantity 0 and are not cut.`}</p> : null}
    </div>
  );
}

/** Locked parts of a layout that was set aside: the next nest builds around them. */
export function KeptParts({ app, kept, library, shelf }: { app: AppState; kept: Layout; library: Library; shelf: Shelf }) {
  const { job: { request, locked, cut }, set, unit, names } = app;
  return (
    <div class="kept">
      <p class="hint">{kept.placements.length} locked piece{kept.placements.length === 1 ? ' is' : 's are'} kept in place. Press Nest to place the remaining pieces around {kept.placements.length === 1 ? 'it' : 'them'}.</p>
      {kept.sheets.every((s) => cut.has(s.id)) ? null : <div class="edit-actions"><button type="button" onClick={() => {
        const done = keptLayout(kept, new Set(keysOn(kept, cut)));
        set({ kept: done.placements.length ? done : null, locked: new Set(keysOn(kept, cut)) });
      }}>Unlock all</button></div>}
      <div class="sheets" style={{ '--column': columnWidth(request, kept) }}>
        {toCutFirst(kept, cut).map((s) => {
          const number = keptNumber(kept, s.id);
          return <SheetFigure key={s.id} request={request} layout={kept} sheet={s.id} unit={unit} number={number} done={cut.has(s.id)}
            picture={<SheetPreview library={library} request={request} layout={kept} sheet={s.id} number={number} names={names} unit={unit} edit={{ selected: null, locked, bad: NONE }} />}>
            {cut.has(s.id) ? <figcaption><SheetRest app={app} shelf={shelf} sheet={s.id} /></figcaption> : null}
          </SheetFigure>;
        })}
      </div>
    </div>
  );
}
