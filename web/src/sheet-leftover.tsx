import { sheetUsage } from './preview';
import type { Library, NestRequest, NestResult, OffcutMode } from './types';
import { lengthText, withUnit } from './units';
import type { Unit } from './units';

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
