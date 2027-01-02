import type { ImportChannel, ImportReport, ImportSelection, Library } from './types.js';

/** Lines that Nestbolt writes itself are never cut outlines of a drawing. */
const WRITTEN = ['COMMON', 'LEADIN', 'SKELETON', 'OFFCUT', 'SHEET', 'DEFECT'];
/** What can be engraved without a layer or colour of its own, in any version of a drawing. */
const WORDS = ['text', 'open', 'around-holes'];
const isColour = (name: string) => /^(#[0-9a-f]{6}|aci:\d+)$/i.test(name);
const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/** The choice that a reduced one was made from: a later version of the drawing may have again what this one lacks. */
const origins = new WeakMap<ImportSelection, ImportSelection>();
export const asChosen = (choice: ImportSelection): ImportSelection => origins.get(choice) ?? choice;
const reducedFrom = (choice: ImportSelection, next: ImportSelection) => { origins.set(next, choice); return next; };
type Choices = Record<string, ImportSelection>;
export const allAsChosen = (choices: Choices): Choices => Object.fromEntries(Object.entries(choices).map(([file, choice]) => [file, asChosen(choice)]));
/** A choice that someone adds to or answers keeps what this version of the drawing could not follow. */
export function amended(choice: ImportSelection = {}, change: Partial<ImportSelection>): ImportSelection {
  const from = asChosen(choice);
  const next = { ...choice, ...change };
  if (from === choice) return next;
  const lost = (from.engraveLayers ?? []).filter((name) => !choice.engraveLayers?.some((n) => same(n, name)));
  return reducedFrom({ ...from, ...change, engraveLayers: [...new Set([...(next.engraveLayers ?? []), ...lost])] }, next);
}
/** What an import keeps of its choice. */
export const applied = (choice?: ImportSelection) => ({ options: choice, ...(choice && asChosen(choice) !== choice ? { chosen: asChosen(choice) } : {}) });

/** A choice without the answer about the drawing's size, which this version does not confirm. */
export function withoutUnit(choice: ImportSelection): ImportSelection {
  const strip = ({ dxfUnitMm: _, svgUnitMm: _s, ...rest }: ImportSelection): ImportSelection => rest;
  const from = asChosen(choice);
  return from === choice ? strip(choice) : reducedFrom(strip(from), strip(choice));
}
export const hasUnit = (choice?: ImportSelection) => choice?.dxfUnitMm !== undefined || choice?.svgUnitMm !== undefined;

/** A choice without its cut layers and colours, once they leave nothing of a drawing to cut. */
export function withoutCuts(file: string, choice: ImportSelection): { choice: ImportSelection; note: string } | null {
  const { layers = [], colors = [], ...rest } = choice;
  if (!layers.length && !colors.length) return null;
  const names = [...(layers.length ? [`cut layer${layers.length > 1 ? 's' : ''} ${layers.join(', ')}`] : []), ...(colors.length ? [`cut colour${colors.length > 1 ? 's' : ''} ${colors.join(', ')}`] : [])];
  return { choice: reducedFrom(asChosen(choice), rest), note: `${file}: nothing in the drawing is ${layers.length && colors.length ? 'both on' : 'on'} the chosen ${names.join(' and in the ')} any more, so what is cut is chosen automatically again` };
}

const leftOut = (report?: ImportReport) => (report?.entries ?? []).reduce((n, e) => n + (e.kind === 'artwork' ? e.left_out : 0), 0);
/** Said when more than before of an engraving layer lies outside the parts: a new part may be drawn there. */
export function outsideNote(file: string, choice: ImportSelection, now: ImportReport, last?: ImportReport): string | null {
  const names = (choice.engraveLayers ?? []).filter((name) => !WORDS.includes(name));
  const n = leftOut(now);
  return names.length && n > leftOut(last) ? `${file}: ${n} drawn ${n === 1 ? 'element lies' : 'elements lie'} outside every part, so ${n === 1 ? 'it is' : 'they are'} not cut and in no file. If one is a new part on ${names.join(', ')}, which is engraved, draw it on a layer that is cut, or take that layer out of Engraving` : null;
}

type Import = NonNullable<Library['imports']>[number];
/** The choices for a drawing that several boards have, once they are one job: `newest` is the import that the job keeps.
 * Boards that chose otherwise have parts that no one import gives, so then the job's `drawing` is none of theirs. */
export function choicesOfAll(newest: Import, all: Import[]): Pick<Import, 'options' | 'chosen' | 'drawing'> {
  const wishes = all.map((i) => i.chosen ?? i.options ?? {});
  const list = (names?: string[]) => JSON.stringify(names && [...names].sort());
  const alike = (kind: 'layers' | 'unticked' | 'colors' | 'sheetLayers') => wishes.every((w) => list(w[kind]) === list(wishes[0][kind]));
  const unit = (w: ImportSelection) => `${w.dxfUnitMm} ${w.svgUnitMm}`;
  if (alike('layers') && alike('unticked') && alike('colors') && alike('sheetLayers') && wishes.every((w) => engraveAlike(w, wishes[0]) && unit(w) === unit(wishes[0]))) {
    return { ...(newest.options ? { options: newest.options } : {}), ...(newest.chosen ? { chosen: newest.chosen } : {}) };
  }
  const own = newest.chosen ?? newest.options ?? {};
  const other = new Set([...(own.layers && alike('layers') ? own.layers : []), ...(own.sheetLayers ?? [])].map((name) => name.toLowerCase()));
  return { drawing: undefined, options: { ...own, layers: alike('layers') ? own.layers : undefined,
    unticked: own.unticked?.filter((name) => wishes.every((w) => w.unticked?.includes(name))), colors: alike('colors') ? own.colors : undefined,
    engraveLayers: [...new Set(wishes.flatMap((w) => w.engraveLayers ?? []))].filter((name) => !other.has(name.toLowerCase())) } };
}

/** Whether two choices engrave the same, so that what differs on the parts differs in the drawing. */
export const engraveAlike = (a?: ImportSelection, b?: ImportSelection): boolean =>
  JSON.stringify([...(a?.engraveLayers ?? [])].sort()) === JSON.stringify([...(b?.engraveLayers ?? [])].sort());

/** The import choices of a drawing for its next version. The engine refuses a layer or colour that a drawing lacks, so
 * those go, and the `notes` name them. They also name layers and colours that are new beside the chosen ones: nobody has
 * decided yet that they are not cut. `last` is the report of the version that the choices were applied to. */
export function carriedOver(file: string, wish: ImportSelection, now: ImportReport, last?: ImportReport): { choice: ImportSelection; notes: string[] } {
  const notes: string[] = [];
  // A drawing that says its units, or an SVG with a real size, needs no answer.
  const fit = (!now.units || now.units.declared) && hasUnit(wish) ? withoutUnit(wish) : wish;
  const [layers, colors] = [now.layers ?? [], now.colors ?? []];
  /** Names as this version spells them, so that its boxes are ticked. */
  const spelt = (names: string[], all: ImportChannel[]) => names.map((name) => (all.find((c) => c.name === name) ?? all.find((c) => same(c.name, name)))?.name ?? name);
  const drawn = (all: ImportChannel[], name: string) => all.some((c) => c.geometry_entities > 0 && same(c.name, name));
  /** Without an outline in the version before, as where a block was missing, there was nothing to leave out, also for who unticked it. */
  const isNew = (kind: 'layers' | 'colors', name: string) => !!last?.[kind] && drawn(now[kind] ?? [], name) && !drawn(last[kind], name);
  const choice = fit.unticked?.some((name) => isNew('layers', name)) ? { ...fit, unticked: fit.unticked.filter((name) => !isNew('layers', name)) } : fit;
  const next = { ...choice };
  const keep = (kind: 'layers' | 'colors' | 'sheetLayers', all: ImportChannel[], what: string, otherwise: string) => {
    if (!choice[kind]) return;
    const gone = choice[kind].filter((name) => !drawn(all, name));
    const left = choice[kind].filter((name) => !gone.includes(name));
    next[kind] = left.length || !gone.length ? spelt(left, all) : undefined;
    if (!gone.length) return;
    notes.push(`${file}: no outline is drawn any more ${what}${gone.length > 1 ? 's' : ''} ${gone.join(', ')}${left.length ? '' : `, so ${otherwise}`}`);
  };
  keep('layers', layers, 'on the chosen cut layer', 'the cut layers are chosen automatically again');
  keep('colors', colors, 'in the chosen cut colour', 'the cut colours are chosen automatically again');
  keep('sheetLayers', layers, 'on the chosen sheet layer', 'the sheet outline is taken from layer SHEET again');
  const engraved = choice.engraveLayers ?? [];
  const missing = engraved.filter((name) => !WORDS.includes(name) && ![...layers, ...colors].some((c) => same(c.name, name)));
  if (engraved.length) next.engraveLayers = spelt(engraved.filter((name) => !missing.includes(name)), [...layers, ...colors]);
  if (missing.length) {
    notes.push(`${file}: nothing is drawn any more ${missing.every(isColour) ? 'in the engraving colour' : 'on the engraving layer'}${missing.length > 1 ? 's' : ''} ${missing.join(', ')}. If it is called something else now, choose that under Engraving: closed shapes that are not engraved can be cut out as holes`);
  }
  for (const [kind, what, all] of [['layers', 'layer', layers], ['colors', 'colour', colors]] as const) {
    if (!next[kind]) continue;
    const added = all.filter((c) => c.geometry_entities > 0 && isNew(kind, c.name) && !WRITTEN.includes(c.name.toUpperCase())
      && ![...next[kind]!, ...engraved, ...(next.sheetLayers ?? [])].some((name) => same(name, c.name))).map((c) => c.name);
    if (added.length) notes.push(`${file}: ${what} ${added.join(', ')} is new in the drawing and is not cut, since other cut ${what}s were chosen for it`);
  }
  return { choice: notes.length ? reducedFrom(choice, next) : next, notes };
}
