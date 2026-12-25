import { SheetPicture } from './sheet-picture';
import { maybeRoll } from './rolls';
import { answered, asRoll, scaled, shapeOf, spotsText, withShape } from './sheet-sizes';
import type { RequestSheet } from './types';
import { sizeText, withUnit } from './units';
import type { AppState } from './use-app';

/** What only a person can say about a leftover that was read from a drawing. Each answer is a step of the job. */
export function SheetQuestions({ app, sheet, number }: { app: AppState; sheet: RequestSheet; number: number }) {
  const { job, change, unit, busy } = app;
  const id = sheet.id!;
  const { from = 'The drawing', others, guess, marks } = job.origins[id] ?? {};
  const long = Math.max(sheet.width_mm, sheet.height_mm);
  const isIt = () => change((j) => answered(j, id, 'others'));
  return (
    <>
      {others?.length ? <div class="guessed-size" role="group" aria-label={`Which outline sheet size ${number} is`}>
        <p>{from} has {others.length + 1} outlines, and this is the largest. Is it the sheet?</p>
        <div class="choices">
          <button type="button" disabled={!!busy} onClick={isIt}>Yes</button>
          {others.map((o) => <button key={o.id} type="button" class="sheet-choice" disabled={!!busy}
            onClick={() => change((j) => answered(withShape(j, id, shapeOf(o), j.origins[id]), id, 'others'))}>
            <SheetPicture sheet={{ ...o, defects_mm: [] }} /> No, this one: {sizeText(o.width_mm, o.height_mm, unit)}</button>)}
        </div>
      </div> : null}
      {guess ? <div class="guessed-size" role="group" aria-label={`Size of sheet size ${number}`}>
        <p>{from} does not say {guess.svg ? 'how big it is' : 'its units'}. How long is this sheet?</p>
        <div class="choices">
          <button type="button" disabled={!!busy} onClick={() => change((j) => answered(j, id, 'guess'))}>{withUnit(long, unit, 1)}</button>
          <button type="button" disabled={!!busy} onClick={() => change((j) => answered(j, id, 'guess', (s) => scaled(s, guess.times)))}>{withUnit(long * guess.times, unit, 1)}</button>
          <small class="hint">{withUnit(long * guess.times, unit, 1)} if it {guess.svg ? 'comes from Illustrator' : 'was drawn in inches'}. Or type its width or height: the rest follows.</small>
        </div>
      </div> : null}
      {marks ? <div class="guessed-size" role="group" aria-label={`Lines inside sheet size ${number}`}>
        <p>{marks.spots.length === 1 ? 'One closed line' : `${marks.spots.length} closed lines`} on {marks.layers.map((l) => `“${l}”`).join(' and ')} {marks.spots.length === 1 ? 'lies' : 'lie'} inside this sheet. {marks.spots.length === 1 ? 'Is it a bad spot' : 'Are they bad spots'}?</p>
        <div class="choices">
          <button type="button" disabled={!!busy} onClick={() => change((j) => answered(j, id, 'marks', (s) => ({ ...s, defects_mm: [...s.defects_mm, ...marks.spots] })))}>Yes, keep parts off {marks.spots.length === 1 ? 'it' : 'them'}</button>
          <button type="button" disabled={!!busy} onClick={() => change((j) => answered(j, id, 'marks'))}>No</button>
        </div>
      </div> : null}
    </>
  );
}

/** Nobody types a length of ten metres for a sheet that lies on a table. */
export function RollQuestion({ app, sheet, number }: { app: AppState; sheet: RequestSheet; number: number }) {
  const { job, change, unit, busy } = app;
  const id = sheet.id!;
  if (!maybeRoll(sheet) || job.origins[id]?.flat) return null;
  return (
    <div class="guessed-size" role="group" aria-label={`Whether sheet size ${number} is a roll`}>
      <p>Is this a roll? Then the parts are packed from its end, and the result says how much to cut off.</p>
      <div class="choices">
        <button type="button" disabled={!!busy} onClick={() => change((j) => asRoll(j, id))}>Yes, {withUnit(Math.min(sheet.width_mm, sheet.height_mm), unit)} wide</button>
        <button type="button" disabled={!!busy} onClick={() => change((j) => ({ ...j, origins: { ...j.origins, [id]: { ...j.origins[id], flat: true } } }))}>No, it is a sheet</button>
      </div>
    </div>
  );
}

/** "leftover 12.dxf, 1 bad spot" */
export const aboutSheet = (from: string | undefined, spots: number) => [from && `From ${from}`, spots ? spotsText(spots) : ''].filter(Boolean).join(', ');
