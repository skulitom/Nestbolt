import { download } from './download';
import { exportFilename, exportSheet } from './engine';
import { SheetPreview, sheetUsage } from './preview';
import type { SheetEdit } from './preview';
import type { Library, NestRequest, NestResult, OffcutMode } from './types';
import { lengthText, withUnit } from './units';
import type { Unit } from './units';

/** The sheets of the result, each with its caption, its "Already cut" mark and its downloads. */
export function ResultSheets(props: {
  library: Library; request: NestRequest; result: NestResult; unit: Unit; sheetEdit?: SheetEdit;
  /** Sheets marked as already cut. */
  cut: ReadonlySet<string>;
  /** Exports wait for a layout that the validator has passed. */
  blocked: boolean;
  lightburnOutline: boolean;
  /** Runs the work, and shows what went wrong. */
  guarded: (work: () => Promise<void>) => () => void;
  cutName: (sheet: string, format: 'svg' | 'dxf') => string;
  downloadOffcut: (sheet: string, mode: OffcutMode, format: 'svg' | 'dxf') => Promise<void>;
  toggleCut: (sheet: string) => void;
}) {
  const { library, request, result, unit, sheetEdit, cut, blocked, lightburnOutline, guarded, cutName, downloadOffcut, toggleCut } = props;
  const lead = request.lead_in;
  return (
    <div class="sheets">
      {result.layout.sheets.map((s) => (
        <figure key={s.id}>
          <SheetPreview library={library} request={request} layout={result.layout} sheet={s.id} unit={unit} leads={result.lead_in ?? undefined} edit={sheetEdit} />
          <figcaption>
            {s.id}
            <label class="check" title="Nest adds nothing to this sheet and leaves its parts where they are"><input type="checkbox" aria-label={`${s.id} is already cut`}
              checked={cut.has(s.id)} disabled={blocked && !cut.has(s.id)} onChange={() => toggleCut(s.id)} /> Already cut</label>
            {(() => {
              const u = sheetUsage(library, request, result.layout, s.id, result.lead_in ?? undefined);
              return u && u.offcut > 0.01 * u.height
                ? <>
                    <span class="usage" title="Clear material above the placed parts">offcut {lengthText(u.width, unit, 0)} × {withUnit(u.offcut, unit, 0)}</span>
                    <button type="button" disabled={blocked} title="Download reusable straight-cut offcut on the SHEET layer" onClick={guarded(() => downloadOffcut(s.id, 'rectangular', 'svg'))}>Offcut SVG</button>
                    <button type="button" disabled={blocked} title="Download reusable straight-cut offcut DXF on the SHEET layer" onClick={guarded(() => downloadOffcut(s.id, 'rectangular', 'dxf'))}>Offcut DXF</button>
                  </>
                : null;
            })()}
            <button type="button" disabled={blocked} title="Download exact true-shape leftover remnant on the SHEET layer" onClick={guarded(() => downloadOffcut(s.id, 'exact', 'svg'))}>Remnant SVG</button>
            {library.lightburn && !cut.has(s.id) ? <button disabled={blocked} onClick={guarded(async () => download(exportFilename(library, result.layout, s.id, 'lbrn2'), await exportSheet(library, request, result.layout, s.id, 'lbrn2', lightburnOutline), 'application/xml'))}>LightBurn</button> : null}
            {(!library.lightburn || lead) && !cut.has(s.id) ? <>
              <button disabled={blocked} onClick={guarded(async () => download(cutName(s.id, 'svg'), await exportSheet(library, request, result.layout, s.id, 'svg'), 'image/svg+xml'))}>{library.lightburn ? 'Cutting SVG' : 'SVG'}</button>
              <button disabled={blocked} onClick={guarded(async () => download(cutName(s.id, 'dxf'), await exportSheet(library, request, result.layout, s.id, 'dxf'), 'application/dxf'))}>{library.lightburn ? 'Cutting DXF' : 'DXF'}</button>
            </> : null}
          </figcaption>
        </figure>
      ))}
    </div>
  );
}
