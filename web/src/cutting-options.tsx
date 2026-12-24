import { LengthInput, LIMITS } from './length-input';
import { NumberInput } from './number-input';
import type { Library, NestRequest } from './types';
import { withUnit } from './units';
import type { AppState } from './use-app';

/** The common-line and lead-in settings of a request, and whether what was entered can be used. */
export function cuttingOf(request: NestRequest, library: Library | null) {
  const common = request.common_line;
  const toolPaths = !!common?.tool_paths;
  const kerf = common?.kerf_mm ?? 0;
  const commonValid = !common || (!library?.lightburn && (toolPaths
    ? common.kerf_mm === undefined || common.kerf_mm === 0
    : Number.isFinite(kerf) && kerf >= 0.05));
  const lead = request.lead_in;
  const leadValid = !lead || (Number.isFinite(lead.kerf_mm) && lead.kerf_mm > 0 && lead.kerf_mm <= 1000
    && lead.length_mm >= 0.5 && lead.length_mm <= 50
    && [lead.outer_angle_degrees, lead.hole_angle_degrees].every(a => Number.isFinite(a) && a >= 0 && a <= 90 && Math.abs(a * 100 - Math.round(a * 100)) <= 1e-9)
    && (!common || (!toolPaths && kerf === lead.kerf_mm)));
  return { common, toolPaths, kerf, commonValid, lead, leadValid };
}

/** Shared cuts between parts, and the room for lead-ins. */
export function CuttingOptions({ app }: { app: AppState }) {
  const { job: { library, request }, update, unit } = app;
  const { common, toolPaths, kerf, commonValid, lead } = cuttingOf(request, library);
  return (
    <>
      <label class="check"><input type="checkbox" disabled={!!library?.lightburn && !request.common_line} checked={!!request.common_line} onChange={(e) => update({ common_line: (e.target as HTMLInputElement).checked ? { kerf_mm: request.lead_in?.kerf_mm ?? 0 } : undefined })} /> Common-line cutting</label>
      {common ? <>
        <label class="check"><input type="checkbox" checked={toolPaths} disabled={!!lead && !toolPaths}
          onChange={(e) => update({ common_line: e.currentTarget.checked
            ? { ...common, tool_paths: true, kerf_mm: undefined }
            : { ...common, tool_paths: undefined, kerf_mm: lead?.kerf_mm ?? 0 } })} /> Drawn lines are tool paths</label>
        {toolPaths ? <>
          <p class="hint">Use this when the drawing already includes the kerf. Parts may touch. Cut both CUT and COMMON without compensation. CUT omits the shared stretches.</p>
          <p class="hint">Only straight outer edges with at least {withUnit(10, unit)} of overlap can share a cut. Check shorter contacts, curves and hole edges for duplicate cuts.</p>
          {!commonValid && !library?.lightburn ? <p class="error">Turn tool paths off and on again to clear the kerf.</p> : null}
        </> : <>
          <label>Kerf <LengthInput limits={LIMITS.kerf} unit={unit} required mm={kerf}
            onMm={(v) => update({ common_line: { ...common, kerf_mm: v }, ...(lead ? { lead_in: { ...lead, kerf_mm: v } } : {}) })} /> {unit}</label>
          <p class="hint">Part spacing uses the entered kerf (at least {withUnit(0.05, unit)}), including inside holes. Only straight outer edges can share a compensated cut on COMMON.</p>
          <p class="hint">CUT keeps the closed outlines. In CAM, replace their shared sections with COMMON and turn off kerf compensation for COMMON.</p>
        </>}
        <label class="check"><input type="checkbox" checked={!!common.search_bonus} onChange={(e) => update({ common_line: { ...common, search_bonus: e.currentTarget.checked } })} /> Search for more shared cuts</label>
        <p class="hint">Use part of the search time to align shared cuts. Compare cutting savings and material use before cutting.</p>
        <label class="check"><input type="checkbox" checked={!!common.allow_part_in_hole} onChange={(e) => update({ common_line: { ...common, allow_part_in_hole: e.currentTarget.checked } })} /> Nest parts inside holes</label>
        {toolPaths || lead ? <p class="hint">Lead-in allowances require finished outlines and cannot be used with drawn tool paths.</p> : null}
      </> : null}
      {library?.lightburn ? <p class="hint">For common-line cutting, export the cut outlines from LightBurn as SVG or DXF and import them here.</p> : null}
      <label class="check"><input type="checkbox" checked={!!lead} disabled={toolPaths && !lead} onChange={(e) => update({ lead_in: e.currentTarget.checked ? { kerf_mm: kerf, length_mm: 3, style: 'line', outer_angle_degrees: 45, hole_angle_degrees: 90 } : undefined })} /> Lead-in allowances</label>
      {lead ? <>
        <div class="grid">
          <label>Lead kerf <LengthInput limits={LIMITS.leadKerf} unit={unit} mm={lead.kerf_mm}
            onMm={(v) => update({ lead_in: { ...lead, kerf_mm: v }, ...(request.common_line ? { common_line: { ...request.common_line, kerf_mm: v } } : {}) })} /> {unit}</label>
          <label>Lead length <LengthInput limits={LIMITS.leadLength} unit={unit} mm={lead.length_mm} onMm={(v) => update({ lead_in: { ...lead, length_mm: v } })} /> {unit}</label>
          <label>Lead style <select value={lead.style} onChange={(e) => update({ lead_in: { ...lead, style: (e.target as HTMLSelectElement).value as 'line' | 'arc' } })}><option value="line">Line</option><option value="arc">Arc</option></select></label>
          <label>Outer lead angle <NumberInput min={0} max={90} step={0.01} value={lead.outer_angle_degrees} toValue={(t) => Number(t)} onValue={(v) => update({ lead_in: { ...lead, outer_angle_degrees: v } })} /> °</label>
          <label>Hole lead angle <NumberInput min={0} max={90} step={0.01} value={lead.hole_angle_degrees} toValue={(t) => Number(t)} onValue={(v) => update({ lead_in: { ...lead, hole_angle_degrees: v } })} /> °</label>
        </div>
        <p class="hint">Enter the measured kerf. Length is the distance along the lead, including an arc. Space is reserved for both cutting directions. Small holes may need a shorter lead or a manual start.</p>
        <p class="hint">In LightBurn, turn off Choose best starting point and LEADIN layer output. Use the reported length and style; outer angles are positive, hole angles negative. Keep lead-out and overcut off.</p>
        {library?.lightburn ? <p class="hint">Download the cutting SVG or DXF for the new starts and lead review paths. The LightBurn file preserves the editable project with its original starts and settings. Cutting files contain cut paths only; keep the project for engraving and images. Open cuts need a manual start.</p> : null}
      </> : null}
    </>
  );
}
