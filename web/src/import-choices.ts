import type { ImportChannel, ImportReport, ImportSelection } from './types';

/** Lines that Nestbolt writes itself are never cut outlines of a drawing. */
const WRITTEN = ['COMMON', 'LEADIN', 'SHEET', 'DEFECT'];
const isColour = (name: string) => /^(#[0-9a-f]{6}|aci:\d+)$/i.test(name);
const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/** The choice that a carried one was made from, for when the version it was made for could not be imported. */
const origins = new WeakMap<ImportSelection, ImportSelection>();
export const asChosen = (choice: ImportSelection): ImportSelection => origins.get(choice) ?? choice;

/** Whether two choices engrave the same, so that what differs on the parts differs in the drawing. */
export const engraveAlike = (a?: ImportSelection, b?: ImportSelection): boolean =>
  JSON.stringify([...(a?.engraveLayers ?? [])].sort()) === JSON.stringify([...(b?.engraveLayers ?? [])].sort());

/** The import choices of a drawing for its next version. The engine refuses a layer or colour that a drawing lacks, so
 * those go, and the `notes` name them. They also name layers and colours that are new beside the chosen ones: nobody has
 * decided yet that they are not cut. `last` is the report of the version that the choices were applied to. */
export function carriedOver(file: string, choice: ImportSelection, now: ImportReport, last?: ImportReport): { choice: ImportSelection; notes: string[] } {
  const notes: string[] = [];
  const next = { ...choice };
  const [layers, colors] = [now.layers ?? [], now.colors ?? []];
  const drawn = (all: ImportChannel[], name: string) => all.some((c) => c.geometry_entities > 0 && same(c.name, name));
  const keep = (kind: 'layers' | 'colors' | 'sheetLayers', all: ImportChannel[], what: string, otherwise: string) => {
    const gone = (choice[kind] ?? []).filter((name) => !drawn(all, name));
    if (!gone.length) return;
    const left = choice[kind]!.filter((name) => !gone.includes(name));
    next[kind] = left.length ? left : undefined;
    notes.push(`${file}: no outline is drawn any more ${what} ${gone.join(', ')}${left.length ? '' : `, so ${otherwise}`}`);
  };
  keep('layers', layers, 'on the chosen cut layer', 'the cut layers are chosen automatically again');
  keep('colors', colors, 'in the chosen cut colour', 'the cut colours are chosen automatically again');
  keep('sheetLayers', layers, 'on the chosen sheet layer', 'the sheet outline is taken from layer SHEET again');
  const engraved = choice.engraveLayers ?? [];
  const missing = engraved.filter((name) => !['text', 'open'].includes(name) && ![...layers, ...colors].some((c) => same(c.name, name)));
  if (missing.length) {
    next.engraveLayers = engraved.filter((name) => !missing.includes(name));
    notes.push(`${file}: nothing is drawn any more ${missing.every(isColour) ? 'in the engraving colour' : 'on the engraving layer'} ${missing.join(', ')}. If it is called something else now, choose that under Engraving: closed shapes that are not engraved can be cut out as holes`);
  }
  for (const [kind, what, all] of [['layers', 'layer', layers], ['colors', 'colour', colors]] as const) {
    if (!next[kind] || !last?.[kind]) continue;
    const added = all.filter((c) => c.geometry_entities > 0 && !last[kind]!.some((l) => same(l.name, c.name)) && !WRITTEN.includes(c.name.toUpperCase())
      && ![...next[kind]!, ...engraved, ...(next.sheetLayers ?? [])].some((name) => same(name, c.name))).map((c) => c.name);
    if (added.length) notes.push(`${file}: ${what} ${added.join(', ')} is new in the drawing and is not cut, since other cut ${what}s were chosen for it`);
  }
  if (notes.length) origins.set(next, choice);
  return { choice: next, notes };
}
