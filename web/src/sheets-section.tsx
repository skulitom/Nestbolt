import { useEffect, useState } from 'preact/hooks';
import { readDrawingFile } from './engine';
import { EngineNote } from './engine-note';
import { turnedSheets } from './fit';
import { blankSheet } from './job';
import type { SheetMessage } from './job';
import { nameOf, outlineIn } from './sheet-outline';
import { SheetSettings } from './sheet-settings';
import { AS_NEEDED } from './rolls';
import { layoutOf, offRoll, restInUse, useRest } from './sheet-rest';
import { ShelfPanel } from './shelf-panel';
import { isStart, lastSheet, lastText, piecesOf, plainSheet, readySizes, rememberSheet, savedText, shapeOf, sheetFrom, startingSheet, withoutSheet, withShape, withSheet } from './sheet-sizes';
import { numberIn } from './sheets';
import { loadSheetPresets, saveSheetPresets } from './storage';
import type { RequestSheet, SheetOrigin, SheetOutline, SheetPreset } from './types';
import { lengthText, withUnit } from './units';
import { sentence } from './use-app';
import type { AppState } from './use-app';
import type { Shelf } from './use-shelf';

/** Values in the list of sizes that are no label of one. */
const [SAME, LAST, PLAIN, REST] = ['same', 'last', 'plain', 'rest of '];

/** What the parts are cut from: the sheet sizes of the job, and the ones to choose from. */
export function SheetsSection({ app, shelf, undo }: { app: AppState; shelf: Shelf; undo: () => void }) {
  const { job, now, change, stay, say, unit, chooseUnit, busy, busyNow, setBusy, setError, inMm, opened, guarded } = app;
  const { request, choices: importChoices, closeGaps, gapLimit, sheetMessages, cut } = job;
  const [customPresets, setCustomPresets] = useState<SheetPreset[]>(() => loadSheetPresets());
  /** The shelf of leftovers is open. */
  const [shown, setShown] = useState(false);
  const turned = turnedSheets(request.parts, request.sheets);
  /** While nobody chose or changed the only sheet: what the job began with. */
  const start = isStart(job);
  const last = lastSheet();
  const before = request.sheets[request.sheets.length - 1];
  const layout = layoutOf(job);
  /** Those of the layout that are cut, and whose rest is not in the list of sheet sizes yet. */
  const cutSheets = (layout?.sheets ?? []).filter((s) => cut.has(s.id) && !offRoll(app, s.id) && !restInUse(app, s.id));
  useEffect(() => { if (busy === 'Nesting…') rememberSheet(job); }, [busy]);

  function choose(value: string) {
    const saved = customPresets.find((p) => p.label === value);
    const size = saved ?? readySizes(unit).find((p) => p.label === value);
    // A saved sheet has a margin of its own; the others take the one in use.
    if (value.startsWith(REST)) guarded(() => useRest(app, value.slice(REST.length)))();
    else if (size) {
      const { sheet, origin } = sheetFrom(size, saved?.margin ?? before?.margins_mm.left);
      change((j) => withSheet(j, sheet, { origin }));
    }
    else if (value === SAME) change((j) => withSheet(j, blankSheet(before.width_mm, before.height_mm, before.margins_mm.left), { beside: true }));
    else if (value === LAST || value === PLAIN) {
      const began = startingSheet(value === LAST ? last : null);
      const { sheets: [sheet], spacing_mm, edge_spacing_mm } = began.request;
      const { length } = began.origins[sheet.id!] ?? {};
      // With the spacings, where nothing else was chosen yet.
      change((j) => (isStart(j) ? { ...j, origins: began.origins, request: { ...j.request, sheets: [sheet], spacing_mm, edge_spacing_mm } } : withSheet(j, sheet, length ? { origin: { length } } : {})));
    }
  }

  const saveSheetAsPreset = (sheet: RequestSheet) => {
    const [w, h, margin] = [sheet.width_mm, sheet.roll ? now().origins[sheet.id!]?.length ?? AS_NEEDED : sheet.height_mm, sheet.margins_mm.left];
    const label = sheet.roll ? savedText({ label: '', w, h, margin, roll: true }, 'mm') : `Saved ${w}×${h} (m${margin})`;
    const next = [...customPresets.filter((p) => p.label !== label), { label, w, h, margin, ...(sheet.roll ? { roll: true } : {}) }];
    setCustomPresets(next);
    saveSheetPresets(next);
  };

  /** Takes a sheet size out, and says what became of its pieces. */
  function remove(id: string) {
    const number = now().request.sheets.findIndex((s) => s.id === id) + 1;
    const { cut: made, toCut } = piecesOf(now(), id);
    change((j) => withoutSheet(j, id));
    const pieces = (n: number) => (n === 1 ? 'piece' : `${n} pieces`);
    if (made || toCut) say({ ways: [{ label: 'Put it back', go: undo }], text: `Sheet size ${number} left the job${made ? ` with the ${pieces(made)} cut from it, so the parts list asks for ${made} fewer` : ''}.${
      toCut ? ` The ${pieces(toCut)} on it ${made ? 'that were still to cut ' : ''}${toCut === 1 ? 'needs' : 'need'} another place: press Nest.` : ''}` });
  }

  /** The shape that a drawing gives a sheet size, with its name and what it asks. */
  const give = (id: string, shape: Partial<RequestSheet>, origin: SheetOrigin, sheetMessages: SheetMessage[] = [], asked?: RequestSheet) => (
    change((j) => ({ ...withShape(j, id, shape, origin, asked), sheetMessages })));

  /** An outline of the drawings at hand. */
  function useSheetOutline(id: string, outline: SheetOutline) {
    const from = outline.source.split('#')[0];
    give(id, { ...shapeOf(outline), name: nameOf(from) }, { from });
  }

  /** Prefers a drawing's SHEET boundary over the cuts placed inside it. */
  async function readOutline(id: string, files: FileList | null) {
    const [file] = files ?? [];
    if (!file) return;
    if (busyNow.current) { setError('Wait for this to finish, or stop it, before opening another drawing.'); return; }
    const here = stay();
    const at = () => now().request.sheets.findIndex((s) => s.id === id);
    const asked = now().request.sheets[at()];
    setError(null); setBusy('Importing sheet outline…');
    try {
      const { dxfUnitMm, svgUnitMm } = importChoices[file.name] ?? {};
      const { shape, origin, messages } = await outlineIn(await readDrawingFile(file), closeGaps ? gapLimit : undefined, { dxfUnitMm, svgUnitMm });
      if (here() && at() >= 0) give(id, shape, origin, messages, asked);
    } catch (e) {
      if (here()) setError(`${sentence(e)} Sheet size ${at() + 1} was not changed.`);
    } finally { setBusy(null); }
  }

  return (
    <section aria-labelledby="sheets-title">
      <div class="section-head">
        <h2 id="sheets-title">Sheets</h2>
        <div class="units" role="radiogroup" aria-label="Units" title="Lengths are shown and typed in this unit. Files, projects and exports stay in millimetres.">
          {(['mm', 'in'] as const).map((u) => <label key={u}>
            <input type="radio" name="units" value={u} checked={unit === u} onChange={() => chooseUnit(u)} />{u}
          </label>)}
        </div>
      </div>
      {sheetMessages.length ? <ul class="sheet-messages">{sheetMessages.map((m) => <li>{typeof m === 'string' ? m
        : `Sheet size ${m.sheet}: ${m.source}, ${lengthText(m.width_mm, unit)} × ${withUnit(m.height_mm, unit)}. Moved to the sheet origin.`}</li>)}</ul> : null}
      {sheetMessages.some((m) => typeof m === 'string' && inMm(m)) ? <EngineNote /> : null}
      {request.sheets.map((s, i) => (
        <SheetSettings key={`${opened} ${s.id}`} app={app} s={s} i={i} start={start} turned={turned}
          useSheetOutline={useSheetOutline} readOutline={readOutline} saveSheetAsPreset={saveSheetAsPreset} remove={remove}
          keep={guarded(() => shelf.keepSize(s))} kept={shelf.there.some((l) => l.id === job.origins[s.id!]?.leftover)} />
      ))}
      <div class="more-sheets">
        <select aria-label="Add a sheet size" value="" onChange={(e) => choose((e.target as HTMLSelectElement).value)}>
          <option value="">{start ? 'Choose another sheet size…' : 'Add sheet size…'}</option>
          {last && start !== 'last' ? <option value={LAST}>Used last: {lastText(last, unit, !!start)}</option> : null}
          {last ? <option value={PLAIN}>Plain sheet: {lastText(plainSheet(), unit, !!start)}</option> : null}
          {cutSheets.map((s) => <option key={s.id} value={`${REST}${s.id}`}>The rest of sheet {numberIn(job, s.id)}, which is cut</option>)}
          {before && !before.roll ? <option value={SAME}>Same size again: {lengthText(before.width_mm, unit)} × {withUnit(before.height_mm, unit)}</option> : null}
          {customPresets.map((p) => <option key={p.label} value={p.label}>{savedText(p, unit)}</option>)}
          {readySizes(unit).map((p) => <option key={p.label} value={p.label}>{p.label}</option>)}
        </select>
        <button type="button" aria-expanded={shown} title="Leftovers that this browser keeps, to use up in a job" onClick={() => setShown(!shown)}>Leftovers{shelf.there.length ? ` (${shelf.there.length})` : ''}</button>
      </div>
      {shown ? <ShelfPanel app={app} shelf={shelf} /> : null}
    </section>
  );
}
