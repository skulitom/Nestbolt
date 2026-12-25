import { sheetUsage } from './preview';
import { offRoll, restInUse, useRest } from './sheet-rest';
import type { Library, NestRequest, NestResult, OffcutMode } from './types';
import { lengthText, withUnit } from './units';
import type { Unit } from './units';
import type { AppState } from './use-app';
import type { Shelf } from './use-shelf';

/** What is left of a sheet of the result, to use again. */
export function SheetLeftover({ library, request, result, sheet, unit, blocked, guarded, downloadOffcut }: {
  library: Library; request: NestRequest; result: NestResult; sheet: string; unit: Unit; blocked: boolean;
  guarded: (work: () => Promise<void>) => () => void;
  downloadOffcut: (sheet: string, mode: OffcutMode, format: 'svg' | 'dxf') => Promise<void>;
}) {
  const u = sheetUsage(library, request, result.layout, sheet, result.lead_in ?? undefined);
  return (
    <>
      {u && u.offcut > 0.01 * u.height ? <>
        <span class="usage" title="Clear material above the placed parts">offcut {lengthText(u.width, unit, 0)} × {withUnit(u.offcut, unit, 0)}</span>
        <button type="button" disabled={blocked} title="Download reusable straight-cut offcut on the SHEET layer" onClick={guarded(() => downloadOffcut(sheet, 'rectangular', 'svg'))}>Offcut SVG</button>
        <button type="button" disabled={blocked} title="Download reusable straight-cut offcut DXF on the SHEET layer" onClick={guarded(() => downloadOffcut(sheet, 'rectangular', 'dxf'))}>Offcut DXF</button>
      </> : null}
      <button type="button" disabled={blocked} title="Download exact true-shape leftover remnant on the SHEET layer" onClick={guarded(() => downloadOffcut(sheet, 'exact', 'svg'))}>Remnant SVG</button>
    </>
  );
}

/** What can be done with the rest of a sheet, beside downloading it: use it in this job, once the sheet is cut, or keep it for another. */
export function SheetRest({ app, shelf, sheet }: { app: AppState; shelf: Shelf; sheet: string }) {
  const { job: { cut }, busy, guarded } = app;
  if (offRoll(app, sheet)) return null;
  return (
    <>
      {cut.has(sheet) && !restInUse(app, sheet) ? <button type="button" disabled={!!busy} title="Adds what is left of this sheet to the sheet sizes of this job" onClick={guarded(() => useRest(app, sheet))}>Use the rest for more parts</button> : null}
      <details class="keep-rest">
        <summary>Keep the rest for another job</summary>
        <button type="button" disabled={!!busy} title="With every edge as the parts leave it" onClick={guarded(() => shelf.keepRest(sheet, 'exact'))}>In its exact shape</button>
        <button type="button" disabled={!!busy} title="What is left above the highest part, cut off straight" onClick={guarded(() => shelf.keepRest(sheet, 'rectangular'))}>As the straight piece above the parts</button>
      </details>
    </>
  );
}
