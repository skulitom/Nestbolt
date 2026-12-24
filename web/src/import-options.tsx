import { ILLUSTRATOR_MM, PIXEL_MM } from './drawing-size';
import { LengthInput, LIMITS } from './length-input';
import type { Library } from './types';
import { withUnit } from './units';
import type { AppState } from './use-app';
import type { Drawings } from './use-drawings';

/**
 * What can be engraved: layers, but not the ones Nestbolt writes cuts, sheets and labels on, colours where
 * a drawing has several, and all text and all open lines if there are some.
 */
const engravable = (report: NonNullable<Library['imports']>[number]['report'], chosen: string[] = []) => {
  const layers = (report.layers ?? [])
    .filter((l) => l.entities > 0 && !['CUT', 'COMMON', 'LEADIN', 'SHEET', 'LABEL'].includes(l.name.toUpperCase())).map((l) => l.name);
  const colors = (report.colors ?? []).filter((c) => /^(#[0-9a-f]{6}|aci:\d+)$/.test(c.name)).map((c) => c.name);
  const text = chosen.includes('text') || (report.entries ?? []).some((e) => e.kind === 'svg_text'
    || (e.kind === 'skipped' && e.reason === 'not_cut_geometry' && ['text', 'TEXT', 'MTEXT'].includes(e.source.entity)));
  const open = (report.entries ?? []).some((e) => e.kind === 'open_artwork') || chosen.includes('open');
  return [
    ...layers.map((name) => ({ name, kind: 'layer' as const })),
    ...(colors.length > 1 ? colors.map((name) => ({ name, kind: 'colour' as const })) : []),
    ...(text && !layers.includes('text') ? [{ name: 'text', kind: 'text' as const }] : []),
    ...(open && !layers.includes('open') ? [{ name: 'open', kind: 'open' as const }] : []),
  ];
};
const num = (e: Event) => Number((e.target as HTMLInputElement).value);

/** How the drawings at hand are read: the gaps that are closed, and for each file its units and what its layers and colours are for. */
export function ImportOptions({ app, drawings }: { app: AppState; drawings: Drawings }) {
  const { job, set, unit, busy } = app;
  const { library, closeGaps, gapLimit, files: lastFiles, choices: importChoices, inventory: importInventory } = job;
  const { setImportChoices, importDrawings } = drawings;
  /** Open the layer choices only when a file needs one: no units in it, or nothing taken from it. */
  const needsChoices = (file: string, report: NonNullable<Library['imports']>[number]['report']) =>
    (!!report.units && !report.units.declared) || !library?.parts.some((p) => p.source.startsWith(`${file}#`));
  if (library?.lightburn) return null;
  return (
    <div class="import-options">
      <label><input type="checkbox" checked={closeGaps} disabled={!!busy}
        onChange={(e) => set({ closeGaps: (e.target as HTMLInputElement).checked })} /> Close larger gaps</label>
      {closeGaps ? <label>Close gaps up to ({unit})<LengthInput limits={LIMITS.gap} unit={unit}
        mm={gapLimit} disabled={!!busy} onMm={(v) => set({ gapLimit: v })} aria-describedby={unit === 'in' ? 'gap-limit-mm' : undefined} /></label> : null}
      {closeGaps && unit === 'in' ? <small class="hint" id="gap-limit-mm">= {withUnit(gapLimit, 'mm')}</small> : null}
      <p class="hint">Gaps up to {withUnit(0.005, unit)} join automatically. Larger repairs are listed with their positions.</p>
      {importInventory.map(({ file, report }) => <details open={needsChoices(file, report)} key={file} class="import-channels">
        <summary>Layers and colours — {file}{(report.layers?.length ?? 0) > 1 || (report.colors?.length ?? 0) > 1
          ? ` (${report.layers?.length ?? 0} layer${report.layers?.length === 1 ? '' : 's'}, ${report.colors?.length ?? 0} colour${report.colors?.length === 1 ? '' : 's'})` : ''}</summary>
        {report.units && !report.units.declared && /\.svg$/i.test(file) ? <label>SVG units per inch — {file}
          <select value={importChoices[file]?.svgUnitMm ?? PIXEL_MM} disabled={!!busy}
            onChange={(e) => setImportChoices((current) => ({ ...current, [file]: { ...current[file], svgUnitMm: num(e) } }))}>
            <option value={PIXEL_MM}>96 (most programs)</option><option value={ILLUSTRATOR_MM}>72 (Adobe Illustrator)</option><option value={1}>25.4 (1 unit = 1 mm)</option>
          </select></label> : report.units && !report.units.declared ? <label>DXF units when missing — {file}
          <select value={importChoices[file]?.dxfUnitMm ?? 1} disabled={!!busy}
            onChange={(e) => setImportChoices((current) => ({ ...current, [file]: { ...current[file], dxfUnitMm: num(e) } }))}>
            <option value={1}>Millimetres</option><option value={25.4}>Inches</option><option value={10}>Centimetres</option>
          </select></label> : report.units ? <p class="hint">File units: {report.units.mm_per_unit} mm per drawing unit.</p> : null}
        {report.cleanup ? <p class="hint">Cleanup: {report.cleanup.duplicate_segments_removed} duplicate segments removed; {report.cleanup.zero_length_segments_removed} zero-length segments removed; {report.cleanup.overlapping_segments_merged} collinear overlaps merged.</p> : null}
        <p class="hint">Automatic selection prefers cut, outline and profile layers. Tick a choice to set a filter; layer and colour filters apply together. Counts include ignored entities.</p>
        {(['layers', 'colors'] as const).map((kind) => <fieldset>
          <legend>{kind === 'layers' ? 'Cut layers' : 'Cut colours'}{importChoices[file]?.[kind] === undefined ? ' (automatic)' : ''}</legend>
          {(report[kind] ?? []).map((entry) => <label key={entry.name}>
            <input type="checkbox" disabled={!!busy} aria-label={`${kind === 'layers' ? 'Layer' : 'Colour'} ${entry.name} in ${file}`}
              checked={importChoices[file]?.[kind]?.includes(entry.name) ?? entry.selected_entities > 0}
              onChange={(e) => {
                const checked = (e.target as HTMLInputElement).checked;
                const before = importChoices[file]?.[kind] ?? (report[kind] ?? []).filter((c) => c.selected_entities > 0).map((c) => c.name);
                const values = checked ? [...new Set([...before, entry.name])] : before.filter((v) => v !== entry.name);
                const engraveLayers = checked
                  ? importChoices[file]?.engraveLayers?.filter((v) => v !== entry.name) : importChoices[file]?.engraveLayers;
                setImportChoices((current) => ({ ...current, [file]: { ...current[file], [kind]: values, engraveLayers } }));
              }} /> {entry.name} <small>{entry.entities} entities · {entry.selected_entities} selected outlines/paths</small>
          </label>)}
        </fieldset>)}
        <fieldset>
          <legend>Sheet outline layers{importChoices[file]?.sheetLayers === undefined ? ' (automatic SHEET)' : ''}</legend>
          {(report.layers ?? []).filter((entry) => entry.geometry_entities > 0).map((entry) => <label key={entry.name}>
            <input type="checkbox" disabled={!!busy} aria-label={`Sheet layer ${entry.name} in ${file}`}
              checked={importChoices[file]?.sheetLayers?.includes(entry.name) ?? entry.name.toUpperCase() === 'SHEET'}
              onChange={(e) => {
                const before = importChoices[file]?.sheetLayers ?? (report.layers ?? []).filter((l) => l.name.toUpperCase() === 'SHEET').map((l) => l.name);
                const values = (e.target as HTMLInputElement).checked ? [...new Set([...before, entry.name])] : before.filter((v) => v !== entry.name);
                setImportChoices((current) => ({ ...current, [file]: { ...current[file], sheetLayers: values, engraveLayers: current[file]?.engraveLayers?.filter((v) => !values.includes(v)) } }));
              }} /> {entry.name}
          </label>)}
        </fieldset>
        {engravable(report, importChoices[file]?.engraveLayers).length ? <fieldset>
          <legend>Engraving, pockets and drilling</legend>
          <p class="hint">Lines and text on a ticked layer or in a ticked colour are not cut. They move with their part and get a layer of their own in the DXF files. Text is drawn as single lines.</p>
          {engravable(report, importChoices[file]?.engraveLayers).map(({ name, kind }) => <label key={`${kind} ${name}`}>
            <input type="checkbox" disabled={!!busy} aria-label={kind === 'text' ? `Engrave all text in ${file}` : kind === 'open' ? `Engrave open lines in ${file}` : `Engraving ${kind} ${name} in ${file}`}
              checked={importChoices[file]?.engraveLayers?.includes(name) ?? false}
              onChange={(e) => {
                const checked = (e.target as HTMLInputElement).checked;
                setImportChoices((current) => {
                  const choice = current[file];
                  const others = (list?: string[]) => list?.filter((v) => v !== name);
                  return { ...current, [file]: { ...choice,
                    engraveLayers: checked ? [...(others(choice?.engraveLayers) ?? []), name] : others(choice?.engraveLayers),
                    // One layer has one use.
                    ...(checked ? { layers: others(choice?.layers)?.length ? others(choice?.layers) : undefined, colors: others(choice?.colors)?.length ? others(choice?.colors) : undefined, sheetLayers: others(choice?.sheetLayers) } : {}) } };
                });
              }} /> {kind === 'text' ? 'All text' : kind === 'open' ? 'Open lines on parts' : name}
          </label>)}
        </fieldset> : null}
        <button disabled={!!busy} onClick={() => setImportChoices((current) => ({ ...current, [file]: { dxfUnitMm: current[file]?.dxfUnitMm, svgUnitMm: current[file]?.svgUnitMm } }))}>Use automatic selection for {file}</button>
      </details>)}
      {lastFiles.length ? <button disabled={!!busy} onClick={() => importDrawings()}>Apply import options</button> : null}
    </div>
  );
}
