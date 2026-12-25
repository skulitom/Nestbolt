import { extractOffcuts } from './engine';
import { withSheet } from './sheet-sizes';
import type { Layout, OffcutMode, Point, Remnant, RequestSheet } from './types';
import type { AppState } from './use-app';

/** The number of a sheet of the layout, as a person counts them. */
export const sheetNumber = (layout: Layout, sheet: string) => layout.sheets.findIndex((s) => s.id === sheet) + 1;

/** Whether the rest of a sheet of the layout is one of the sheet sizes already. */
export const restInUse = ({ job }: AppState, sheet: string) => Object.values(job.origins).some((o) => o.rest === sheet);

/** Whether a sheet of the layout is a piece of a roll. The roll itself is what is left of that. */
export const offRoll = ({ job }: AppState, sheet: string) => {
  const size = layoutOf(job)?.sheets.find((s) => s.id === sheet)?.stock_id;
  return !!job.request.sheets.find((s) => s.id === size)?.roll;
};

/** The layout on screen or, while a change has set it aside, what of it is cut or locked. */
export const layoutOf = ({ result, kept }: AppState['job']) => result?.layout ?? kept;

/** What is left of a sheet of the layout when its pieces are cut out: the largest piece first. */
export async function leftOf({ now, busyNow }: AppState, sheet: string, mode: OffcutMode): Promise<{ remnants: Remnant[]; of: RequestSheet; number: number }> {
  if (busyNow.current) throw new Error('Wait for this to finish, or stop it, before keeping what is left of a sheet.');
  const { library, request } = now();
  const layout = layoutOf(now());
  const of = request.sheets.find((s) => s.id === layout?.sheets.find((t) => t.id === sheet)?.stock_id);
  if (!library || !layout || !of) throw new Error('That sheet is not in the layout any more.');
  const number = sheetNumber(layout, sheet);
  // What is cut is cut, though the list may ask for fewer by now; and other parts may have no place yet.
  const copies = new Map<string, number>();
  for (const p of layout.placements) copies.set(p.part_id, Math.max(copies.get(p.part_id) ?? 0, p.copy_index + 1));
  const parts = request.parts.map((p) => ({ ...p, quantity: Math.max(p.quantity, copies.get(p.id) ?? 0) }));
  const { remnants } = await extractOffcuts(library, { ...request, parts, ...(request.mode === 'all' ? { allow_missing: true } : {}) }, layout, sheet, { mode });
  if (!remnants.length) throw new Error(`Nothing of sheet ${number} is left that a part could be cut from.`);
  return { remnants: remnants.sort((a, b) => b.area_mm2 - a.area_mm2), of, number };
}

/** Adds the rest of a sheet that is cut to the job, as a sheet that lies where that one lay. */
export async function useRest(app: AppState, sheet: string) {
  const { now, change, stay, say } = app;
  const here = stay();
  const { remnants, of, number } = await leftOf(app, sheet, 'exact');
  if (!here() || restInUse({ ...app, job: now() }, sheet)) return;
  const outline_mm = remnants.flatMap(({ origin_mm: [x0, y0], outline_mm }) => {
    const there = (points: Point[]) => points.map(([x, y]): Point => [x + x0, y + y0]);
    return outline_mm.map(({ outer, holes }) => ({ outer: there(outer), holes: holes.map(there) }));
  });
  change((j) => withSheet(j, { name: `Rest of ${of.name?.trim() || `sheet ${number}`}`, width_mm: of.width_mm, height_mm: of.height_mm, margins_mm: of.margins_mm, defects_mm: [],
    outline_mm, outline_tolerance_mm: of.outline_tolerance_mm, count: 1, use_first: true }, { origin: { rest: sheet }, beside: true }));
  say({ text: `The rest of sheet ${number} is sheet size ${now().request.sheets.length} now, and is used first. Press Nest to put the other parts on it.` });
}
