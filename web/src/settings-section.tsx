import { CuttingOptions, cuttingOf } from './cutting-options';
import { fillCountBlocker, fillQuantity } from './fill-count';
import { LengthInput, LIMITS } from './length-input';
import { NumberInput } from './number-input';
import type { Mode } from './types';
import { cores } from './use-app';
import type { AppState } from './use-app';
import { workersFor } from './worker-policy';

/** How the parts are nested. */
export function SettingsSection({ app }: { app: AppState }) {
  const { job, change, set, update, part, unit, busy, keeping } = app;
  const { library, request, seconds, workers, seed, repeatable } = job;
  const { common, kerf } = cuttingOf(request, library);
  const fillBlocker = fillCountBlocker(request, keeping > 0);
  /** "As many as fit" for the one design on the one sheet size: Fill the sheets, Count 1, and a quantity above what
   * the sheet can hold, which is the count search's request (docs/SCORING.md). */
  const asManyAsFit = () => {
    const [p] = request.parts, [s] = request.sheets, lp = p && part(p.id);
    if (!lp || fillBlocker) return;
    // Common-line cutting replaces the part spacing; 0 keeps the bound safe there.
    const quantity = fillQuantity(lp, s, request.common_line ? 0 : request.spacing_mm);
    change((j) => ({ ...j, sets: 1, request: { ...j.request, mode: 'fill_area', parts: [{ ...p, quantity }], sheets: [{ ...s, count: 1 }] } }));
  };
  const actualWorkers = library ? workersFor(library, request, workers) : workers;
  return (
    <section aria-labelledby="settings-title">
      <h2 id="settings-title">Settings</h2>
      <div class="grid">
        <label>Part spacing <LengthInput limits={LIMITS.spacing} unit={unit} disabled={!!common} mm={common ? kerf : request.spacing_mm} onMm={(v) => update({ spacing_mm: v })} /> {unit}</label>
        <label>Edge spacing <LengthInput limits={LIMITS.spacing} unit={unit} mm={request.edge_spacing_mm} onMm={(v) => update({ edge_spacing_mm: v })} /> {unit}</label>
        <label>Goal <select value={request.mode} onChange={(e) => update({ mode: (e.target as HTMLSelectElement).value as Mode })}>
          <option value="all">Place every part</option>
          <option value="fill_area">Fill the sheets (most area)</option>
          <option value="fill_priority">Fill by priority</option>
        </select></label>
        <label>Time <NumberInput min={1} max={300} value={seconds} toValue={(t) => Math.min(300, Math.max(1, Number(t)))} onValue={(v) => set({ seconds: v })} /> s</label>
      </div>
      {common ? null : <p class="hint spacing-hint">Part spacing must hold the cut: the cutter’s width, or the kerf.</p>}
      {request.parts.length === 1 ? <p class="fill-count-action">
        <button type="button" aria-describedby="fill-count-hint" disabled={!!busy || !!fillBlocker} onClick={asManyAsFit}>As many as fit</button>
        <span class="hint" id="fill-count-hint">{fillBlocker
          ?? 'Fills one sheet with copies of this design: sets Fill the sheets, Count 1 and a quantity above what the sheet can hold. Hundreds of copies need more Time.'}</span>
      </p> : null}
      <CuttingOptions app={app} />
      <details class="advanced">
        <summary>Advanced</summary>
        <label class="check"><input type="checkbox" checked={!!request.quick_start} onChange={(e) => update({ quick_start: (e.target as HTMLInputElement).checked || undefined })} /> Quick initial layout</label>
        <p class="hint">Start with a simple arrangement, then improve it. May use more material.</p>
        <div class="grid">
          <label title="Complex drawings and large quantities use fewer workers to limit memory">Workers <NumberInput min={1} max={cores} value={workers} toValue={(t) => Math.min(cores, Math.max(1, Number(t)))} onValue={(v) => set({ workers: v })} /></label>
          <label>Seed <NumberInput min={0} value={seed} toValue={(t) => Math.max(0, Math.round(Number(t)))} onValue={(v) => set({ seed: v })} /></label>
          <label class="check"><input type="checkbox" checked={repeatable} onChange={(e) => set({ repeatable: (e.target as HTMLInputElement).checked })} /> Repeatable</label>
        </div>
        {actualWorkers < workers ? <p class="hint">This drawing will use {actualWorkers} {actualWorkers === 1 ? 'worker' : 'workers'} to limit memory.</p> : null}
      </details>
    </section>
  );
}
