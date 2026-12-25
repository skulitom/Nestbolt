import type { ComponentChildren } from 'preact';
import { useEffect, useMemo, useRef } from 'preact/hooks';
import { download } from './download';
import { placementKey } from './edit';
import { exportFilename, exportSheet } from './engine';
import { pointing } from './pointing';
import { SheetPreview } from './preview';
import type { SheetEdit } from './preview';
import { layoutBounds } from './preview-geometry';
import { columnWidth, SheetFigure } from './sheet-figure';
import { SheetLeftover } from './sheet-leftover';
import { sheetNumber, stockOf, toCutFirst } from './sheets';
import type { Library, NestRequest, NestResult, OffcutMode, PartLabels, PartName, Placement } from './types';
import type { Unit } from './units';

interface Shown { library: Library; request: NestRequest; result: NestResult; unit: Unit; names: ReadonlyMap<string, PartName>; labels: PartLabels | null; sheetEdit?: SheetEdit }

/** The picture of one sheet. It is drawn again only when something on it has changed: a thousand pieces take their time. */
function Picture({ library, request, result, unit, names, labels, sheetEdit, sheet }: Shown & { sheet: string }) {
  const { layout, lead_in } = result;
  const on = useMemo(() => new Set(layout.placements.filter((p) => p.sheet_id === sheet).map(placementKey)), [layout, sheet]);
  // What is done with the pieces of the other sheets is no concern of this one.
  const selected = sheetEdit?.selected && on.has(sheetEdit.selected) ? sheetEdit.selected : null;
  const draft = sheetEdit?.draft && on.has(sheetEdit.draft.key) ? sheetEdit.draft : null;
  const { locked, bad } = sheetEdit ?? {};
  const latest = useRef(sheetEdit);
  latest.current = sheetEdit;
  const edit = useMemo((): SheetEdit | undefined => (locked && bad ? { selected, draft, locked, bad,
    // A tap beside the pieces of one sheet also lets go of a piece on another.
    onSelect: (key) => latest.current?.onSelect?.(key), onMove: (key, to) => latest.current?.onMove?.(key, to),
    onDraft: (key, to) => latest.current?.onDraft?.(key, to), onKey: (key, event) => latest.current?.onKey?.(key, event) } : undefined), [selected, draft, locked, bad]);
  return useMemo(() => <SheetPreview library={library} request={request} layout={layout} sheet={sheet} number={sheetNumber(layout, sheet)} names={names} labels={labels}
    unit={unit} leads={lead_in ?? undefined} edit={edit} />, [library, request, layout, sheet, names, labels, unit, lead_in, edit]);
}

/** Where to look on a sheet that is shown larger: at the piece that is chosen, or first at the one nearest to the middle of all pieces. */
function lookAt({ library, request, result, sheetEdit }: Shown, sheet: string, larger: boolean): [number, number] | null {
  const { layout } = result;
  const { width_mm: w, height_mm: h } = stockOf(request, layout, sheet);
  const middle = (placements: Placement[]) => { const b = layoutBounds(library, { ...layout, placements }).get(sheet); return b && [(b[0] + b[2]) / 2, (b[1] + b[3]) / 2]; };
  const on = layout.placements.filter((p) => p.sheet_id === sheet);
  const chosen = on.find((p) => placementKey(p) === sheetEdit?.selected);
  if (!chosen && larger) return null;
  const all = middle(on);
  if (!all) return null;
  const far = (at?: number[]) => (at ? Math.hypot(at[0] - all[0], at[1] - all[1]) : Infinity);
  const [x, y] = middle(chosen ? [chosen] : []) ?? on.map((p) => middle([p])).reduce((a, b) => (far(b) < far(a) ? b : a)) ?? all;
  return [x / w, 1 - y / h];
}

/** The sheets of the result, each with its heading, its picture, its "Already cut" mark and its downloads. */
export function ResultSheets(props: Shown & {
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
  /** What else can be done with what is left of a sheet. */
  rest: (sheet: string) => ComponentChildren;
}) {
  const { library, request, result, unit, cut, blocked, lightburnOutline, guarded, cutName, downloadOffcut, toggleCut, rest } = props;
  const { layout } = result;
  const lead = request.lead_in;
  /** The box that was ticked last. Its sheet moves to its new place among the others, and the browser forgets where the focus was. */
  const ticked = useRef<HTMLInputElement | null>(null);
  useEffect(() => { ticked.current?.focus({ preventScroll: true }); ticked.current = null; }, [cut]);
  return (
    <div class="sheets" style={{ '--column': columnWidth(request, layout) }} {...pointing}>
      {toCutFirst(layout, cut).map((s) => {
        const n = sheetNumber(layout, s.id);
        const done = cut.has(s.id);
        return (
          <SheetFigure key={s.id} request={request} layout={layout} sheet={s.id} unit={unit} among={layout.sheets.length} done={done}
            look={(larger) => lookAt(props, s.id, larger)} picture={<Picture {...props} sheet={s.id} />}>
            <figcaption>
              <label class="check" title="Nest adds nothing to this sheet and leaves its pieces where they are"><input type="checkbox" aria-label={`Sheet ${n} is already cut`}
                checked={done} disabled={blocked && !done}
                // The second click of a double click would land on the sheet that has taken this one's place.
                onClick={(e) => { if (e.detail > 1) e.preventDefault(); }}
                onChange={(e) => { ticked.current = e.currentTarget; toggleCut(s.id); }} /> Already cut</label>
              {library.lightburn && !done ? <button type="button" disabled={blocked} onClick={guarded(async () => download(exportFilename(library, layout, s.id, 'lbrn2'), await exportSheet(library, request, layout, s.id, 'lbrn2', lightburnOutline), 'application/xml'))}>Sheet {n} LightBurn</button> : null}
              {(!library.lightburn || lead) && !done ? <>
                <button type="button" disabled={blocked} onClick={guarded(async () => download(cutName(s.id, 'svg'), await exportSheet(library, request, layout, s.id, 'svg'), 'image/svg+xml'))}>Sheet {n} {library.lightburn ? 'cutting SVG' : 'SVG'}</button>
                <button type="button" disabled={blocked} onClick={guarded(async () => download(cutName(s.id, 'dxf'), await exportSheet(library, request, layout, s.id, 'dxf'), 'application/dxf'))}>Sheet {n} {library.lightburn ? 'cutting DXF' : 'DXF'}</button>
              </> : null}
              <div class="what-is-left">
                <SheetLeftover library={library} request={request} result={result} sheet={s.id} unit={unit} blocked={blocked} guarded={guarded} downloadOffcut={downloadOffcut} />
                {rest(s.id)}
              </div>
            </figcaption>
          </SheetFigure>
        );
      })}
    </div>
  );
}
