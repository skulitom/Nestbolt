import { useRef, useState } from 'preact/hooks';
import { LengthInput, LIMITS } from './length-input';
import { NumberInput } from './number-input';
import { OutlineFromPhoto } from './photo-dialog';
import { SheetPicture } from './sheet-picture';
import { aboutSheet, RollQuestion, SheetQuestions } from './sheet-questions';
import { piecesOf, spotsIn, withLength, withSide } from './sheet-sizes';
import type { RequestSheet, SheetOrigin, SheetOutline } from './types';
import { lengthText, toMm, withUnit } from './units';
import { emptyBox } from './use-app';
import type { AppState } from './use-app';

/** The settings of one sheet size: `s`, the request's sheet number `i`. */
export function SheetSettings(props: {
  app: AppState; s: RequestSheet; i: number;
  /** Set while nobody chose or changed the only sheet: what the job began with. */
  start: SheetOrigin['start'];
  /** Sheets that stand the other way round than the first, by number. */
  turned: number[];
  useSheetOutline: (id: string, outline: SheetOutline) => void;
  /** Reads the outline of this sheet from a drawing. */
  readOutline: (id: string, files: FileList | null) => void;
  saveSheetAsPreset: (sheet: RequestSheet) => void;
  /** Puts it on the shelf of leftovers, as it is; it is there already when `kept`. */
  keep: () => void;
  kept: boolean;
  remove: (id: string) => void;
}) {
  const { app, s, i, start, turned, useSheetOutline, readOutline, saveSheetAsPreset, keep, kept, remove } = props;
  const { job, unit, busy, change, updateSheet } = app;
  const { request, library, origins } = job;
  const id = s.id!;
  const { from, length } = origins[id] ?? {};
  const file = useRef<HTMLInputElement>(null);
  /** A drawing is held over this sheet. */
  const [over, setOver] = useState(false);
  const shaped = !!s.outline_mm?.length;
  const spots = spotsIn(s);
  const pieces = piecesOf(job, id);
  const m = s.margins_mm;
  const side = (which: 'width_mm' | 'height_mm', margins: number) => ({ mm: s[which], unit, limits: LIMITS.sheet, decimals: shaped ? 2 : undefined,
    onMm: (mm: number) => change((j) => withSide(j, id, which, mm)),
    refuse: (mm: number) => (!(mm > 0 && mm <= 100_000) ? `That is no size for a sheet, so it stays ${withUnit(s[which], unit, 1)}.`
      : mm <= margins ? `The margins leave nothing of that, so it stays ${withUnit(s[which], unit, 1)}.` : null) });
  return (
    <fieldset class={`sheet-row${over ? ' over' : ''}`} onDragOver={(e) => { if (e.dataTransfer?.types.includes('Files')) { e.preventDefault(); setOver(true); } }}
      onDragLeave={(e) => { if (!(e.relatedTarget instanceof Node && e.currentTarget.contains(e.relatedTarget))) setOver(false); }}
      onDrop={(e) => { e.preventDefault(); setOver(false); readOutline(id, e.dataTransfer?.files ?? null); }}>
      <legend>Sheet size {i + 1}{start === 'last' ? ', as used last' : ''}</legend>
      {shaped || spots || from || s.name !== undefined ? <div class="sheet-about">
        <SheetPicture sheet={s} />
        <div>
          <input type="text" aria-label={`Name of sheet size ${i + 1}`} placeholder="Its name" value={s.name ?? ''} onInput={(e) => updateSheet(i, { name: e.currentTarget.value })} />
          <p class="hint">{aboutSheet(from, spots)}</p>
        </div>
      </div> : null}
      <SheetQuestions app={app} sheet={s} number={i + 1} />
      <label>Width <LengthInput {...side('width_mm', m.left + m.right)} /> {unit}</label>
      {s.roll ? <label title="How much there is of the roll. Leave it empty for as much as the parts need.">Length <LengthInput class="roll-length" placeholder="as needed" mm={length} unit={unit} limits={LIMITS.sheet}
        refuse={(mm) => (Number.isNaN(mm) || mm > m.bottom + m.top ? null : 'The margins leave nothing of that.')} onMm={(mm, text) => change((j) => withLength(j, id, text.trim() ? mm : undefined))} /> {unit}</label>
        : <label>Height <LengthInput {...side('height_mm', m.bottom + m.top)} /> {unit}</label>}
      <RollQuestion app={app} sheet={s} number={i + 1} />
      {turned.includes(i) ? <div class="turned-sheet" role="note">Another sheet {s.width_mm > s.height_mm ? 'stands upright and this one lies flat' : 'lies flat and this one stands upright'}. If the grain runs along the long side of both, parts would be cut across it here.{' '}
        {shaped || s.defects_mm.length ? 'Enter this sheet the other way round.'
          : <button type="button" disabled={!!busy} onClick={() => updateSheet(i, { width_mm: s.height_mm, height_mm: s.width_mm })}>Turn it to {lengthText(s.height_mm, unit)} × {withUnit(s.width_mm, unit)}</button>}</div> : null}
      {s.roll && length === undefined ? null : <label>Count <NumberInput min={1} placeholder="∞" value={s.count ?? null}
        toValue={(t) => t ? Math.max(1, Number(t)) : null} onValue={(v) => updateSheet(i, { count: v, ...(v ? {} : { use_first: undefined }) })} /></label>}
      {(request.sheets.length > 1 || s.use_first || shaped) && !(s.roll && length === undefined) ? <label title="Fill these sheets before the others, for example to use up a leftover. Without it, the search uses the least material overall.">
        <input type="checkbox" checked={!!s.use_first} disabled={!!busy} aria-label={`Use sheet size ${i + 1} first`}
          onChange={(e) => updateSheet(i, (e.target as HTMLInputElement).checked ? { use_first: true, count: s.count ?? 1 } : { use_first: undefined })} /> Use first</label> : null}
      <label>Margin <LengthInput limits={LIMITS.margin} unit={unit} mm={m.left}
        refuse={(v) => (2 * v >= Math.min(s.width_mm, s.height_mm) ? `That leaves nothing of the sheet, so it stays ${withUnit(m.left, unit)}.` : null)}
        onMm={(v) => updateSheet(i, { margins_mm: { left: v, right: v, top: v, bottom: v } })} /> {unit}</label>
      {!shaped && m.left > 0 && request.edge_spacing_mm > 0
        ? <span class="hint">Parts stay {withUnit(m.left + request.edge_spacing_mm, unit)} from the sheet edge: this margin plus Edge spacing.</span> : null}
      {shaped && m.left > request.edge_spacing_mm
        ? <span class="hint">Margin counts from the rectangle around this outline. Edge spacing keeps parts off the outline itself.</span> : null}
      {s.roll ? null : <span class="sheet-shape">
        <button type="button" disabled={!!busy} title="For a leftover of any shape: closed lines inside its outline are bad spots. A drawing can be dropped here too." onClick={() => file.current?.click()}>Outline from a drawing…</button>
        <input ref={file} hidden type="file" accept=".svg,.dxf" aria-label={`Outline from a drawing for sheet size ${i + 1}`} disabled={!!busy} onClick={emptyBox}
          onChange={(e) => readOutline(id, e.currentTarget.files)} />
        <OutlineFromPhoto app={app} sheet={i} />
        {shaped ? <button type="button" class="link" disabled={!!busy} aria-label={`Use the full rectangle for sheet size ${i + 1}`}
          onClick={() => updateSheet(i, { outline_mm: [], outline_tolerance_mm: 0, from_import: undefined })}>Use the full rectangle</button> : null}
      </span>}
      {library?.sheet_outlines?.length && !s.roll ? <label>Imported sheet outline
        <select aria-label={`Imported sheet outline for sheet size ${i + 1}`} value="" disabled={!!busy}
          onChange={(e) => {
            const outline = library.sheet_outlines?.find((o) => o.id === (e.target as HTMLSelectElement).value);
            if (outline) useSheetOutline(id, outline);
          }}>
          <option value="">Choose an outline…</option>
          {library.sheet_outlines.map((o) => <option value={o.id}>{o.id} — {lengthText(o.width_mm, unit)} × {lengthText(o.height_mm, unit)} {unit}</option>)}
        </select></label> : null}
      {s.roll ? null : <details>
        <summary>Bad spots ({spots})</summary>
        {spots > s.defects_mm.length ? <p class="hint">{spots - s.defects_mm.length === 1 ? 'One is part of the outline' : `${spots - s.defects_mm.length} are part of the outline`}.</p> : null}
        {s.defects_mm.map((d, k) => {
          const xs = d.outer.map((p) => p[0]); const ys = d.outer.map((p) => p[1]);
          const at = (mm: number) => lengthText(Math.round(mm * 1000) / 1000, unit);
          return <div key={k} class="defect-row">{`${at(Math.min(...xs))}, ${at(Math.min(...ys))} → ${at(Math.max(...xs))}, ${at(Math.max(...ys))} ${unit}`}
            <button class="icon" aria-label="Remove bad spot" onClick={() => updateSheet(i, { defects_mm: s.defects_mm.filter((_, j) => j !== k) })}>×</button></div>;
        })}
        <p class="hint">Parts keep off a bad spot. Measure it from the bottom left corner of the sheet, as the preview shows it.</p>
        <form key={unit} class="defect-form" onSubmit={(e) => {
          e.preventDefault();
          const f = new FormData(e.target as HTMLFormElement);
          const [x, y, w, h] = ['x', 'y', 'w', 'h'].map((k) => Number(f.get(k)));
          // Each corner is converted from the typed unit, so 1 + 2 in is exactly 76.2 mm.
          const c = (v: number) => toMm(v, unit);
          if (w > 0 && h > 0) updateSheet(i, { defects_mm: [...s.defects_mm, { outer: [[c(x), c(y)], [c(x + w), c(y)], [c(x + w), c(y + h)], [c(x), c(y + h)]], holes: [] }] });
        }}>
          {([['x', 'x, from left', 'From left'], ['y', 'y, from bottom', 'From bottom'], ['w', 'w, wide', 'Wide'], ['h', 'h, high', 'High']] as const).map(([k, title, text]) => <label key={k}>
            {text} <input name={k} type="number" step="any" aria-label={`Bad spot ${title}`} /> {unit}</label>)}
          <button type="submit">Add bad spot</button>
        </form>
      </details>}
      {kept ? <span class="hint">Kept for other jobs</span> : s.roll || !(shaped || spots || s.count || s.use_first)
        ? <button type="button" disabled={!!busy} onClick={() => saveSheetAsPreset(s)} title="Save this sheet size in your browser">Save preset</button>
        // One that is cut is used up.
        : s.count && s.count <= pieces.sheets ? null
          : <button type="button" disabled={!!busy} onClick={keep} title="Puts it on the shelf of leftovers in this browser: its shape, bad spots, margin and count">Keep for other jobs</button>}
      {request.sheets.length < 2 ? null : pieces.cut
        ? <button type="button" disabled={!!busy} aria-label={`Remove sheet size ${i + 1}, with what is cut from it`} title="They are made, so that many fewer are left to nest" onClick={() => remove(id)}>Remove, with the {pieces.cut === 1 ? 'piece' : `${pieces.cut} pieces`} cut from it</button>
        : <button class="icon" aria-label={`Remove sheet size ${i + 1}`} onClick={() => remove(id)}>×</button>}
    </fieldset>
  );
}
