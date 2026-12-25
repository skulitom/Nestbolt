import { EngineNote } from './engine-note';
import { sheetNumber } from './sheets';
import type { NestResult } from './types';
import { lengthText, withUnit } from './units';
import type { AppState } from './use-app';

/** What the layout means for the cutting: shared cuts, and the leads that need a look. */
export function CuttingReports({ app, result }: { app: AppState; result: NestResult }) {
  const { unit, inMm, label } = app;
  return (
    <>
      {result.common_line?.length ? <div class="common-line-report">
        <h3>Common-line cuts</h3>
        {result.common_line.map((r) => <p key={r.sheet_id}>Sheet {sheetNumber(result.layout, r.sheet_id)}: {lengthText(r.cut_length_without_common_mm, unit, 1)} → {lengthText(r.cut_length_with_common_mm, unit, 1)} {unit} of cutting; {withUnit(r.saved_length_mm, unit, 1)} saved ({(100 * r.saved_fraction).toFixed(1)}%). {r.contours_without_common} closed contours become {r.paths_with_common} cutting paths after replacing the shared sections.</p>)}
      </div> : null}
      {result.lead_in ? <div class="lead-report" tabIndex={0} role="region" aria-label="Lead allowance details">
        <h3>Lead allowances</h3>
        <p>{result.lead_in.reserved_contours}/{result.lead_in.expected_contours} contours have checked space. {result.lead_in.flagged_contours} need manual attention.</p>
        {result.lead_in.parts.some(p => p.flags.some(f => inMm(f.reason))) ? <EngineNote /> : null}
        {result.lead_in.parts.flatMap(p => [
          ...p.flags.map(f => <p class="error" key={`${p.part_id}-${p.copy_index}-f${f.contour_index}`}>{label(p.part_id)} #{p.copy_index + 1}, contour {f.contour_index + 1}: {f.reason} Disable the native lead for this contour or change its start manually.</p>),
          ...p.reservations.filter(r => r.shortened).map(r => <p key={`${p.part_id}-${p.copy_index}-s${r.contour_index}`}>{label(p.part_id)} #{p.copy_index + 1}, contour {r.contour_index + 1}: use a {withUnit(r.length_mm, unit, 1)} lead.</p>),
        ])}
        <p class="hint">LEADIN is a red review layer. Assign separate cut settings to contours with different angles or shortened lengths before enabling LightBurn’s own leads.</p>
      </div> : null}
    </>
  );
}
