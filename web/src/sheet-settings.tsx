import { LengthInput, LIMITS } from './length-input';
import { NumberInput } from './number-input';
import { OutlineFromPhoto } from './photo-dialog';
import type { Library, NestRequest, RequestSheet, SheetOutline } from './types';
import { lengthText, toMm, withUnit } from './units';
import type { Unit } from './units';
import type { AppState } from './use-app';

/** The settings of one sheet size: `s`, the request's sheet number `i`. */
export function SheetSettings(props: {
  app: AppState; s: RequestSheet; i: number; request: NestRequest; library: Library | null; unit: Unit; busy: string | null;
  /** Sheets that stand the other way round than the first, by number. */
  turned: number[];
  update: (change: Partial<NestRequest>) => void;
  updateSheet: (i: number, change: Partial<RequestSheet>) => void;
  useSheetOutline: (i: number, outline: SheetOutline) => void;
  onRemnant: (i: number, list: FileList | null) => void;
  saveSheetAsPreset: (sheet: RequestSheet) => void;
}) {
  const { s, i, request, library, unit, busy, turned, update, updateSheet, useSheetOutline, onRemnant, saveSheetAsPreset } = props;
  return (
    <fieldset class="sheet-row">
      <legend>Sheet size {i + 1}</legend>
      <label>Width <LengthInput limits={LIMITS.sheet} unit={unit} mm={s.width_mm} onMm={(v) => updateSheet(i, { width_mm: v })} /> {unit}</label>
      <label>Height <LengthInput limits={LIMITS.sheet} unit={unit} mm={s.height_mm} onMm={(v) => updateSheet(i, { height_mm: v })} /> {unit}</label>
      {turned.includes(i) ? <div class="turned-sheet" role="note">Another sheet {s.width_mm > s.height_mm ? 'stands upright and this one lies flat' : 'lies flat and this one stands upright'}. If the grain runs along the long side of both, parts would be cut across it here.{' '}
        {s.outline_mm?.length || s.defects_mm.length ? 'Enter this sheet the other way round.'
          : <button type="button" disabled={!!busy} onClick={() => updateSheet(i, { width_mm: s.height_mm, height_mm: s.width_mm })}>Turn it to {lengthText(s.height_mm, unit)} × {withUnit(s.width_mm, unit)}</button>}</div> : null}
      <label>Count <NumberInput min={1} placeholder="∞" value={s.count ?? null}
        toValue={(t) => t ? Math.max(1, Number(t)) : null} onValue={(v) => updateSheet(i, { count: v, ...(v ? {} : { use_first: undefined }) })} /></label>
      {request.sheets.length > 1 || s.use_first ? <label title="Fill these sheets before the others, for example to use up a leftover. Without it, the search uses the least material overall.">
        <input type="checkbox" checked={!!s.use_first} disabled={!!busy} aria-label={`Use sheet size ${i + 1} first`}
          onChange={(e) => updateSheet(i, (e.target as HTMLInputElement).checked ? { use_first: true, count: s.count ?? 1 } : { use_first: undefined })} /> Use first</label> : null}
      <label>Margin <LengthInput limits={LIMITS.margin} unit={unit} mm={s.margins_mm.left}
        onMm={(m) => updateSheet(i, { margins_mm: { left: m, right: m, top: m, bottom: m } })} /> {unit}</label>
      {!s.outline_mm?.length && s.margins_mm.left > 0 && request.edge_spacing_mm > 0
        ? <span class="hint">Parts stay {withUnit(s.margins_mm.left + request.edge_spacing_mm, unit)} from the sheet edge: this margin plus Edge spacing.</span> : null}
      {s.outline_mm?.length && s.margins_mm.left > request.edge_spacing_mm
        ? <span class="hint">Margin counts from the rectangle around this outline. Edge spacing keeps parts off the outline itself.</span> : null}
      {s.outline_mm?.length ? (
        <span class="remnant">Remnant outline
          <button class="icon" aria-label={`Use the full rectangle for sheet size ${i + 1}`}
            onClick={() => updateSheet(i, { outline_mm: [], outline_tolerance_mm: 0, from_import: undefined })}>×</button></span>
      ) : (
        <label class="remnant">Remnant outline <input type="file" accept=".svg,.dxf" aria-label={`Remnant outline for sheet size ${i + 1}`}
          disabled={!!busy} onChange={(e) => onRemnant(i, (e.target as HTMLInputElement).files)} /></label>
      )}
      <OutlineFromPhoto app={props.app} sheet={i} />
      {library?.sheet_outlines?.length ? <label>Imported sheet outline
        <select aria-label={`Imported sheet outline for sheet size ${i + 1}`} value="" disabled={!!busy}
          onChange={(e) => {
            const outline = library.sheet_outlines?.find((s) => s.id === (e.target as HTMLSelectElement).value);
            if (outline) useSheetOutline(i, outline);
          }}>
          <option value="">Choose an outline…</option>
          {library.sheet_outlines.map((o) => <option value={o.id}>{o.id} — {lengthText(o.width_mm, unit)} × {lengthText(o.height_mm, unit)} {unit}</option>)}
        </select></label> : null}
      <details>
        <summary>Defects ({s.defects_mm.length})</summary>
        {s.defects_mm.map((d, k) => {
          const xs = d.outer.map((p) => p[0]); const ys = d.outer.map((p) => p[1]);
          const at = (mm: number) => lengthText(mm, unit);
          return <div key={k} class="defect-row">{`${at(Math.min(...xs))}, ${at(Math.min(...ys))} → ${at(Math.max(...xs))}, ${at(Math.max(...ys))} ${unit}`}
            <button class="icon" aria-label="Remove defect" onClick={() => updateSheet(i, { defects_mm: s.defects_mm.filter((_, j) => j !== k) })}>×</button></div>;
        })}
        <p class="hint">Parts keep off a defect. Measure it from the bottom left corner of the sheet, as the preview shows it.</p>
        <form key={unit} class="defect-form" onSubmit={(e) => {
          e.preventDefault();
          const f = new FormData(e.target as HTMLFormElement);
          const [x, y, w, h] = ['x', 'y', 'w', 'h'].map((k) => Number(f.get(k)));
          // Each corner is converted from the typed unit, so 1 + 2 in is exactly 76.2 mm.
          const c = (v: number) => toMm(v, unit);
          if (w > 0 && h > 0) updateSheet(i, { defects_mm: [...s.defects_mm, { outer: [[c(x), c(y)], [c(x + w), c(y)], [c(x + w), c(y + h)], [c(x), c(y + h)]], holes: [] }] });
        }}>
          {([['x', 'x, from left', 'From left'], ['y', 'y, from bottom', 'From bottom'], ['w', 'w, wide', 'Wide'], ['h', 'h, high', 'High']] as const).map(([k, title, text]) => <label key={k}>
            {text} <input name={k} type="number" step="any" aria-label={`Defect ${title}`} /> {unit}</label>)}
          <button type="submit">Add defect</button>
        </form>
      </details>
      <button type="button" disabled={!!busy} onClick={() => saveSheetAsPreset(s)} title="Save this sheet size in your browser">Save preset</button>
      {request.sheets.length > 1 ? <button class="icon" aria-label={`Remove sheet size ${i + 1}`} onClick={() => update({ sheets: request.sheets.filter((_, j) => j !== i) })}>×</button> : null}
    </fieldset>
  );
}
