import { useState } from 'preact/hooks';
import { importSheet, readDrawingFile } from './engine';
import { EngineNote } from './engine-note';
import { turnedSheets } from './fit';
import { blankSheet } from './job';
import type { SheetMessage } from './job';
import { SheetSettings } from './sheet-settings';
import { loadSheetPresets, saveSheetPresets } from './storage';
import type { RequestSheet, SheetOutline, SheetPreset } from './types';
import { lengthText, withUnit } from './units';
import type { Unit } from './units';
import { sentence } from './use-app';
import type { AppState } from './use-app';

/** `name` starts the label in inches; presets saved in the browser have none. */
const SAME_SIZE = 'same';
const PRESETS: (SheetPreset & { name?: string })[] = [
  { label: 'Diode laser 300×200', name: 'Diode laser', w: 300, h: 200, margin: 5 },
  { label: 'Glowforge / 12×12 in (304.8×304.8)', name: 'Glowforge', w: 304.8, h: 304.8, margin: 5 },
  { label: 'CO2 bed 600×400', name: 'CO2 bed', w: 600, h: 400, margin: 5 },
  { label: 'Plywood 1220×2440', name: 'Plywood', w: 1220, h: 2440, margin: 5 },
  { label: 'Sheet metal 1250×2500', name: 'Sheet metal', w: 1250, h: 2500, margin: 5 },
  { label: 'Sheet metal 1500×3000', name: 'Sheet metal', w: 1500, h: 3000, margin: 5 },
  { label: 'Fabric roll 1500 × 10 m', name: 'Fabric roll', w: 1500, h: 10000, margin: 5 },
];

/** A preset's label in the shown unit. Its stored label, in millimetres, stays its name in the list and the browser. */
function presetText(preset: SheetPreset & { name?: string }, unit: Unit) {
  if (unit === 'mm') return preset.label;
  const size = `${lengthText(preset.w, unit)}×${lengthText(preset.h, unit)} in`;
  return preset.name ? `${preset.name} ${size}` : `Saved ${size} (m${lengthText(preset.margin, unit)})`;
}

/** What the parts are cut from: the sheet sizes of the job, and the ones to choose from. */
export function SheetsSection({ app }: { app: AppState }) {
  const { job, change, stay, update, updateSheet, unit, chooseUnit, busy, setBusy, setError, inMm, opened } = app;
  const { library, request, choices: importChoices, closeGaps, gapLimit, sheetMessages } = job;
  const [customPresets, setCustomPresets] = useState<SheetPreset[]>(() => loadSheetPresets());
  const allPresets = [...customPresets, ...PRESETS];
  const turned = turnedSheets(request.parts, request.sheets);

  const saveSheetAsPreset = (sheet: RequestSheet) => {
    const margin = sheet.margins_mm.left;
    const label = `Saved ${sheet.width_mm}×${sheet.height_mm} (m${margin})`;
    const next = [...customPresets.filter((p) => p.label !== label), { label, w: sheet.width_mm, h: sheet.height_mm, margin }];
    setCustomPresets(next);
    saveSheetPresets(next);
  };

  function useSheetOutline(i: number, outline: SheetOutline, sheetMessages: SheetMessage[] = [
    { sheet: i + 1, source: outline.source, width_mm: outline.width_mm, height_mm: outline.height_mm }]) {
    change((j) => ({ ...j, sheetMessages, request: { ...j.request, sheets: j.request.sheets.map((s, k) => (k === i ? { ...s,
      width_mm: outline.width_mm, height_mm: outline.height_mm, outline_mm: outline.outline_mm, outline_tolerance_mm: outline.tolerance_mm,
      from_import: undefined } : s)) } }));
  }

  /** Prefer a drawing's SHEET boundary over the cuts placed inside it. */
  async function onRemnant(i: number, list: FileList | null) {
    if (!list?.length) return;
    const [file] = list;
    const here = stay();
    setError(null); setBusy('Importing sheet outline…');
    try {
      const result = await importSheet(await readDrawingFile(file), closeGaps ? gapLimit : undefined,
        { dxfUnitMm: importChoices[file.name]?.dxfUnitMm, svgUnitMm: importChoices[file.name]?.svgUnitMm });
      if (result.outlines.length !== 1) throw new Error(`${file.name} contains ${result.outlines.length} separate sheet outlines. Import it as a drawing and choose its sheet outline by name, or save the desired outline in a separate file.`);
      const [outline] = result.outlines;
      if (here()) useSheetOutline(i, outline, [`Sheet size ${i + 1}: ${outline.source}, moved to the sheet origin.`, ...result.warnings]);
    } catch (e) {
      if (here()) setError(`${sentence(e)} Sheet size ${i + 1} was not changed.`);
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
        <SheetSettings key={`${opened} ${i}`} app={app} s={s} i={i} request={request} library={library} unit={unit} busy={busy} turned={turned}
          update={update} updateSheet={updateSheet} useSheetOutline={useSheetOutline} onRemnant={onRemnant} saveSheetAsPreset={saveSheetAsPreset} />
      ))}
      <select aria-label="Add a sheet size" value="" onChange={(e) => {
        const chosen = (e.target as HTMLSelectElement).value;
        const last = request.sheets[request.sheets.length - 1];
        if (chosen === SAME_SIZE && last) update({ sheets: [...request.sheets, blankSheet(last.width_mm, last.height_mm, last.margins_mm.left)] });
        const preset = allPresets.find((p) => p.label === chosen);
        // A saved sheet has a margin of its own; the others take the one in use.
        if (preset) update({ sheets: [...request.sheets, blankSheet(preset.w, preset.h, customPresets.includes(preset) ? preset.margin : last?.margins_mm.left ?? preset.margin)] });
      }}>
        <option value="">Add sheet size…</option>
        {request.sheets.length ? <option value={SAME_SIZE}>Same size again: {lengthText(request.sheets[request.sheets.length - 1].width_mm, unit)} × {withUnit(request.sheets[request.sheets.length - 1].height_mm, unit)}</option> : null}
        {allPresets.map((p) => <option key={p.label} value={p.label}>{presetText(p, unit)}</option>)}
      </select>
    </section>
  );
}
