import { LengthInput } from './length-input';
import { NumberInput } from './number-input';
import { askedCuts, firstSkeletonCuts, isKerf, isPieces, knownKerf, SKELETON_KERF, USUAL_KERF } from './skeleton-cuts';
import type { NestRequest, RequestSheet, SkeletonCuts, SkeletonCutsOptions, SkeletonSheet } from './types';
import { lengthText, withUnit, type Unit } from './units';

/** A width of cut to read. Three quarters of 0.3 are 0.22499999999999998 to a computer, and 0.23 here. */
const fine = (mm: number, unit: Unit, text = withUnit) => text(unit === 'in' ? mm : Number(Number(mm.toFixed(6)).toFixed(2)), unit);
const area = (s: SkeletonSheet) => s.piece_width_mm * s.piece_height_mm;

/** The largest piece of the sheets that are cut up, and whether each sheet has to say its own. */
function pieces(plan: SkeletonCuts, unit: Unit) {
  const sheets = plan.sheets.filter((s) => s.count > 0);
  const size = (s: SkeletonSheet) => `${lengthText(s.piece_width_mm, unit, 0)} × ${withUnit(s.piece_height_mm, unit, 0)}`;
  return { largest: sheets.length ? sheets.reduce((a, b) => (area(b) > area(a) ? b : a)) : null,
    differ: new Set(sheets.map(size)).size > 1 };
}

/** The tick for skeleton cuts, their settings, and what comes of them. `plan` is the last answer of the engine. */
export function SkeletonSettings(props: {
  cuts: SkeletonCutsOptions | undefined; onCuts: (cuts: SkeletonCutsOptions | undefined) => void;
  plan: SkeletonCuts | undefined; isAllCut: boolean; request: NestRequest; sheet: RequestSheet; unit: Unit;
}) {
  const { cuts, onCuts, plan, isAllCut, request, sheet, unit } = props;
  const known = knownKerf(request), most = `${SKELETON_KERF[unit].max} ${unit}`;
  return <>
    <label class="check sheet-marks"><input type="checkbox" checked={!!cuts} onChange={(e) => onCuts(e.currentTarget.checked ? firstSkeletonCuts(sheet) : undefined)} />
      <span>Skeleton cuts <small class="hint">break up the scrap between the parts for lifting it off, on layer SKELETON. Cut them after the parts.</small></span></label>
    {cuts ? <div class="skeleton-options" role="group" aria-label="Skeleton cuts">
      <label>Cut direction <select value={cuts.direction} onChange={(e) => onCuts({ ...cuts, direction: e.currentTarget.value as SkeletonCutsOptions['direction'] })}>
        <option value="horizontal">Horizontal</option><option value="vertical">Vertical</option></select></label>
      <label>Pieces per sheet <NumberInput min={2} max={50} step={1} required value={cuts.pieces} toValue={Number} onValue={(n) => onCuts({ ...cuts, pieces: n })} /></label>
      {known ? <span>Cut width (kerf) {withUnit(known, unit)}, as for the {request.lead_in ? 'lead-ins' : 'common lines'}.</span>
        // An empty box leaves the width to the engine. One that holds something else than a number reads as empty too.
        : <label onInput={(e) => { if ((e.target as HTMLInputElement).validity.badInput) onCuts({ ...cuts, kerf_mm: NaN }); }}>
          Cut width (kerf) <LengthInput limits={SKELETON_KERF} unit={unit} mm={cuts.kerf_mm} placeholder={lengthText(USUAL_KERF, unit)}
            onMm={(v, text) => onCuts({ ...cuts, kerf_mm: text.trim() ? v : undefined })} /> {unit}</label>}
      {isPieces(cuts.pieces) ? null : <p class="error">Enter a whole number of pieces from 2 to 50.</p>}
      {isKerf(known || cuts.kerf_mm) ? null : <p class="error">Enter a cut width from {SKELETON_KERF[unit].min} to {most}.</p>}
      {isAllCut ? <p>Without an offcut line the whole sheet is cut up, its unused part too.</p> : null}
      {plan && askedCuts(request, cuts) ? <Outcome plan={plan} isUsual={!known && cuts.kerf_mm === undefined} unit={unit} /> : null}
    </div> : null}
  </>;
}

function Outcome({ plan, isUsual, unit }: { plan: SkeletonCuts; isUsual: boolean; unit: Unit }) {
  const { largest, differ } = pieces(plan, unit);
  if (!largest) return <p>No sheet gets these cuts. The reason is below each one.</p>;
  const [width, height] = [lengthText(largest.piece_width_mm, unit, 0), withUnit(largest.piece_height_mm, unit, 0)];
  return <p role="status">
    {differ ? <strong>{plan.pieces} pieces of scrap per sheet, the largest up to {width} × {height}.</strong>
      : <strong>{plan.pieces} pieces of scrap per sheet, each up to {width} × {height}.</strong>}
    {' '}<span>The cuts end {fine(plan.gap_mm, unit)} before the parts. Right for a cut {fine(plan.kerf_range_mm[0], unit, lengthText)} to {fine(plan.kerf_range_mm[1], unit)} wide: a wider one goes into the parts, a narrower one can leave the scrap joined.</span>
    {isUsual ? <>{' '}<span>Plasma and flame cut wider than that: enter the width of your cut.</span></> : null}
  </p>;
}

/** What a sheet's caption says of its cuts. While an edited layout is checked it is out of sight and keeps its room: a caption
 * that goes and comes back would move the sheets below it. */
export function SkeletonNote({ plan, sheet, isCurrent, unit }: { plan: SkeletonCuts | undefined; sheet: string; isCurrent: boolean; unit: Unit }) {
  const cuts = plan?.sheets.find((s) => s.sheet_id === sheet);
  if (!plan || !cuts) return null;
  return <span class="usage skeleton-note" style={isCurrent ? undefined : { visibility: 'hidden' }}>
    {cuts.count ? pieces(plan, unit).differ
      ? <span>{cuts.count} skeleton cut{cuts.count === 1 ? '' : 's'}, pieces of up to {lengthText(cuts.piece_width_mm, unit, 0)} × {withUnit(cuts.piece_height_mm, unit, 0)}</span>
      : <span>{cuts.count} skeleton cut{cuts.count === 1 ? '' : 's'}</span>
      : <span>{cuts.no_cuts === 'remnant' ? 'No skeleton cuts: this sheet has an outline of its own.' : cuts.no_cuts
        ? 'No skeleton cuts: there is no scrap where they would run.' : 'No skeleton cuts: a defect stops them, and the scrap stays joined.'}</span>}
    {cuts.count && cuts.defect_in_the_way ? <>{' · '}<span>A defect stops a cut: the scrap stays joined there.</span></> : null}
  </span>;
}
