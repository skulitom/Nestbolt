import type { Layout, Placement } from './types';

const TURN = 2 * Math.PI;

/** The same part in the same place, to a thousandth of a millimetre. */
function near(a: Placement, b: Placement): boolean {
  const [s, t] = [a.transform, b.transform];
  const turn = (((s.rotation_radians - t.rotation_radians) % TURN) + TURN) % TURN;
  return a.part_id === b.part_id && s.mirrored === t.mirrored
    && Math.abs(s.translation[0] - t.translation[0]) <= 1e-3 && Math.abs(s.translation[1] - t.translation[1]) <= 1e-3
    && Math.min(turn, TURN - turn) <= 1e-6;
}

function samePlaces(a: Placement[], b: Placement[]): boolean {
  if (a.length !== b.length) return false;
  const left = [...b];
  return a.every((p) => {
    const i = left.findIndex((q) => near(p, q));
    if (i >= 0) left.splice(i, 1);
    return i >= 0;
  });
}

/** Sheets with the same parts in the same places, by the first of each kind, so that its cut file serves for
 * all of them. Sheets in `cut` have no files and are left out. As the engine's `same_sheets`. */
export function sameSheets(layout: Layout, cut: ReadonlySet<string>): Map<string, string[]> {
  const held = new Map<string, Placement[]>();
  for (const p of layout.placements) {
    const on = held.get(p.sheet_id);
    if (on) on.push(p); else held.set(p.sheet_id, [p]);
  }
  const kinds: { stock: string; places: Placement[]; ids: string[] }[] = [];
  for (const { id, stock_id: stock } of layout.sheets) {
    if (cut.has(id)) continue;
    const places = held.get(id) ?? [];
    const kind = kinds.find((k) => k.stock === stock && samePlaces(k.places, places));
    if (kind) kind.ids.push(id); else kinds.push({ stock, places, ids: [id] });
  }
  return new Map(kinds.filter((k) => k.ids.length > 1).map((k) => [k.ids[0], k.ids.slice(1)]));
}
