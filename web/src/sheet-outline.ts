import { guessedSize, isUnitMessage } from './drawing-size';
import { importSheet } from './engine';
import { shapeOf } from './sheet-sizes';
import type { ImportSelection, Polygon, RequestSheet, SheetOrigin, SheetOutline } from './types';

/** More outlines than this in one file are parts, not a choice of sheets. */
const MOST = 8;

export const nameOf = (file: string) => file.replace(/\.[^.]+$/, '');

/** The outline of a leftover in a drawing, and what only a person can say about it. `messages` are the engine's. */
export async function outlineIn(file: { name: string; text: string }, closeGapsMm: number | undefined, choice: ImportSelection): Promise<{
  shape: Partial<RequestSheet>; origin: SheetOrigin; messages: string[] }> {
  const { outlines, warnings, imports: [{ report }] } = await importSheet(file, closeGapsMm, choice);
  if (outlines.length > MOST) throw new Error(`${file.name} has ${outlines.length} closed outlines, so it looks like a drawing of parts. The outline of a sheet needs a file of its own, or a layer called SHEET.`);
  const [sheet, ...others] = [...outlines].sort((a, b) => b.width_mm * b.height_mm - a.width_mm * a.height_mm);
  const guess = guessedSize(file.name, report, choice);
  const left = (report.entries ?? []).flatMap((e) => (e.kind === 'left_out_of_sheet' ? e.layers : []));
  const spots = left.length ? await marksOn(file, closeGapsMm, { ...choice, layers: left }, sheet).catch(() => []) : [];
  return {
    shape: { ...shapeOf(sheet), name: nameOf(file.name) },
    origin: { from: file.name, ...(others.length ? { others } : {}), ...(guess ? { guess: { svg: guess.svg, times: guess.otherUnit / guess.unit } } : {}),
      ...(spots.length ? { marks: { layers: left, spots } } : {}) },
    // What is asked beside the sheet is not said above it as well.
    messages: warnings.filter((w) => !(guess && isUnitMessage(w, file.name)) && !(spots.length && / inside this outline and (is|are) left out\./.test(w))),
  };
}

/** The closed lines on these layers that lie on the sheet, from its corner. */
async function marksOn(file: { name: string; text: string }, closeGapsMm: number | undefined, choice: ImportSelection, sheet: SheetOutline): Promise<Polygon[]> {
  const { outlines } = await importSheet(file, closeGapsMm, choice);
  return outlines.flatMap(({ origin_mm: [x0, y0], width_mm, height_mm, outline_mm }) => {
    const [x, y] = [x0 - sheet.origin_mm[0], y0 - sheet.origin_mm[1]];
    const on = x < sheet.width_mm && y < sheet.height_mm && x + width_mm > 0 && y + height_mm > 0;
    return on ? outline_mm.map(({ outer }) => ({ outer: outer.map(([px, py]): [number, number] => [px + x, py + y]), holes: [] })) : [];
  });
}
