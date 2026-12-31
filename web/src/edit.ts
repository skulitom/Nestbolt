import { partGeometry } from './types.js';
import type { Layout, Library, Placement, Point, Rotations, Transform } from './types.js';

/** How the engine names one placed copy, in reports and exports. */
export const placementKey = (p: { part_id: string; copy_index: number }) => `${p.part_id}#${p.copy_index}`;

const RADIANS = Math.PI / 180;
const TURN = 2 * Math.PI;

function apply(t: Transform, [x, y]: Point): Point {
  const px = t.mirrored ? -x : x;
  const c = Math.cos(t.rotation_radians);
  const s = Math.sin(t.rotation_radians);
  return [c * px - s * y + t.translation[0], s * px + c * y + t.translation[1]];
}

/** Centre of a part's bounding box in the part's own coordinates. */
function centre(library: Library, partId: string): Point {
  const part = library.parts.find((p) => p.id === partId);
  if (!part) return [0, 0];
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (const polygon of partGeometry(part)) for (const [x, y] of polygon.outer) {
    x0 = Math.min(x0, x); y0 = Math.min(y0, y);
    x1 = Math.max(x1, x); y1 = Math.max(y1, y);
  }
  return Number.isFinite(x0) ? [(x0 + x1) / 2, (y0 + y1) / 2] : [0, 0];
}

/** The placement turned or mirrored in place: the centre of its bounding box stays where it is. */
export function reoriented(library: Library, placement: Placement, rotation_radians: number, mirrored: boolean): Transform {
  const c = centre(library, placement.part_id);
  const [wx, wy] = apply(placement.transform, c);
  const [ox, oy] = apply({ translation: [0, 0], rotation_radians, mirrored }, c);
  return { translation: [wx - ox, wy - oy], rotation_radians, mirrored };
}

/**
 * The next angle a part may take, in radians within one turn. A list steps to
 * its next entry, a step by one step, and free rotation by 15 degrees, or by 1
 * degree when `fine`. Angles are computed as the engine computes them, so an
 * allowed angle is matched exactly.
 */
export function nextRotation(rotations: Rotations, current: number, direction: 1 | -1 = 1, fine = false): number {
  const degrees = ((current / RADIANS) % 360 + 360) % 360;
  const wrap = (d: number) => ((d % 360) + 360) % 360;
  if (rotations.kind === 'list') {
    if (!rotations.degrees.length) return current;
    const distance = (d: number) => { const gap = Math.abs(wrap(d) - degrees); return Math.min(gap, 360 - gap); };
    let nearest = 0;
    rotations.degrees.forEach((d, i) => { if (distance(d) < distance(rotations.degrees[nearest])) nearest = i; });
    const n = rotations.degrees.length;
    return rotations.degrees[(nearest + direction + n) % n] * RADIANS;
  }
  if (rotations.kind === 'step') {
    const count = Math.ceil(360 / rotations.degrees);
    const index = ((Math.round(degrees / rotations.degrees) + direction) % count + count) % count;
    return (index * rotations.degrees) * RADIANS;
  }
  const next = wrap(degrees + direction * (fine ? 1 : 15)) * RADIANS;
  return next >= TURN ? 0 : next;
}

/** A copy of the layout with one placement's transform replaced. */
export function withTransform(layout: Layout, key: string, transform: Transform): Layout {
  return { ...layout, placements: layout.placements.map((p) => (placementKey(p) === key ? { ...p, transform } : p)) };
}

/** A copy of the layout holding only the placements whose key is in `keys`, on the sheets they use. */
export function keptLayout(layout: Layout, keys: ReadonlySet<string>): Layout {
  const placements = layout.placements.filter((p) => keys.has(placementKey(p)));
  const used = new Set(placements.map((p) => p.sheet_id));
  return { ...layout, sheets: layout.sheets.filter((s) => used.has(s.id)), placements };
}

/** The layout with each part under its new id, for parts imported again. `by` is how far a part is from its place in the
 * drawing before: the engine turns and moves it from there, so its placement makes up for it and the copy stays where it is.
 * Placements of parts that `now` lacks are left out. */
export function renamed(layout: Layout, now: ReadonlyMap<string, { id: string; by: Point }>): Layout {
  const placements = layout.placements.flatMap((p) => {
    const part = now.get(p.part_id);
    if (!part) return [];
    const [dx, dy] = part.by;
    if (!dx && !dy) return [{ ...p, part_id: part.id }];
    const [x, y] = apply({ ...p.transform, translation: [0, 0] }, [dx, dy]);
    const [tx, ty] = p.transform.translation;
    return [{ ...p, part_id: part.id, transform: { ...p.transform, translation: [tx - x, ty - y] as Point } }];
  });
  return usedSheets({ ...layout, placements });
}

/** Keys of the placements on the given sheets. */
export const keysOn = (layout: Layout, sheets: ReadonlySet<string>): string[] =>
  layout.placements.filter((p) => sheets.has(p.sheet_id)).map(placementKey);

/** Keys of the placements a report's violations name. */
export function violating(layout: Layout, violations: { placements?: number[] }[]): Set<string> {
  const keys = new Set<string>();
  for (const v of violations) for (const i of v.placements ?? []) {
    const p = layout.placements[i];
    if (p) keys.add(placementKey(p));
  }
  return keys;
}

/** Keep existing copy numbers where possible. A later sheet may have been cut first, so a high copy
 * number needs a free number in a smaller order. As in the engine, never move that copy on the sheet.
 * The app checks that the quantities cover all the locks before nesting or joining boards. */
export function fitting(layout: Layout, request: { parts: { id: string; quantity: number }[] }): Layout {
  const quantity = new Map(request.parts.map((p) => [p.id, p.quantity]));
  const taken = new Set(layout.placements.map(placementKey));
  const next = new Map<string, number>();
  const placements = layout.placements.flatMap((p) => {
    const limit = quantity.get(p.part_id) ?? 0;
    if (p.copy_index < limit) return [p];
    let index = next.get(p.part_id) ?? 0;
    while (index < limit && taken.has(placementKey({ ...p, copy_index: index }))) index++;
    next.set(p.part_id, index + 1);
    return index < limit ? [{ ...p, copy_index: index }] : [];
  });
  return usedSheets({ ...layout, placements });
}

const OF_A_PAIR: Record<string, (one: string, other: string) => string> = {
  overlap: (one, other) => `${one} and ${other} overlap`,
  clearance: (one, other) => `${one} and ${other} are closer than the part spacing`,
};
const OF_ONE: Record<string, (name: string) => string> = {
  edge_clearance: (name) => `${name} is too close to the sheet edge or a defect`,
  containment: (name) => `${name} is outside the usable sheet`,
  rotation: (name) => `${name} is at an angle this part does not allow`,
  mirror: (name) => `${name} is mirrored, which this part does not allow`,
};

/**
 * The validator's violations in the app's words, each once: placements are
 * named by part and copy, and a pair that overlaps is not also listed as too close.
 */
export function problems(violations: { code: string; message: string; placements?: number[] }[], layout: Layout,
  label: (id: string) => string = (id) => id): string[] {
  const pair = (v: { placements?: number[] }) => [...(v.placements ?? [])].sort((a, b) => a - b).join('/');
  const overlapping = new Set(violations.filter((v) => v.code === 'overlap').map(pair));
  const found = new Set<string>();
  for (const v of violations) {
    if (v.code === 'total_overlap' && overlapping.size) continue;
    if (v.code === 'clearance' && overlapping.has(pair(v))) continue;
    const names = (v.placements ?? []).flatMap((i) => {
      const p = layout.placements[i];
      return p ? [`${label(p.part_id)} #${p.copy_index + 1}`] : [];
    });
    const [one, other] = names;
    found.add((other ? OF_A_PAIR[v.code]?.(one, other) : one && OF_ONE[v.code]?.(one)) || v.message.replace(/^placements? [\d/]+:\s*/, ''));
  }
  return [...found];
}

/** A copy of the layout without the sheets that hold no part. */
export function usedSheets(layout: Layout): Layout {
  const used = new Set(layout.placements.map((p) => p.sheet_id));
  return used.size === layout.sheets.length ? layout : { ...layout, sheets: layout.sheets.filter((s) => used.has(s.id)) };
}
