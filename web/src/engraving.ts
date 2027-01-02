import type { ImportReport, LibraryPart } from './types';

/** Which of the downloaded files miss what is not cut: an SVG drawing's own marks stay on its parts in SVG files. */
export const missingFrom = (file: string) => (/\.svg$/i.test(file) ? 'the DXF files' : 'the DXF and SVG files');

/** What a drawing has on its parts that is neither cut nor chosen for engraving, so that DXF files miss it. */
export interface Unengraved { file: string; texts: number; lines: number }

/** Layers that were not taken as cut outlines, such as pockets and drilling, with their number of shapes. */
export interface LeftLayers { file: string; layers: { name: string; count: number }[] }

/** Null once someone has chosen the cut layers or colours: what is left out then is their choice. */
export function leftLayers(file: string, report: ImportReport,
  choice: { layers?: string[]; colors?: string[]; sheetLayers?: string[]; engraveLayers?: string[] } = {}): LeftLayers | null {
  if (choice.layers || choice.colors) return null;
  const used = new Set([...(choice.engraveLayers ?? []), ...(choice.sheetLayers ?? [])]);
  // Nestbolt writes its own lines on these, and a layer that is cut in part has one use already.
  const cut = new Set((report.layers ?? []).filter((l) => l.selected_entities > 0).map((l) => l.name));
  const counts = new Map<string, number>();
  for (const e of report.entries ?? []) {
    if (e.kind !== 'not_selected' || !e.layer || used.has(e.layer) || cut.has(e.layer)
      || ['CUT', 'COMMON', 'LEADIN', 'SKELETON', 'OFFCUT', 'SHEET', 'DEFECT'].includes(e.layer.toUpperCase())) continue;
    counts.set(e.layer, (counts.get(e.layer) ?? 0) + e.count);
  }
  return counts.size ? { file, layers: [...counts].map(([name, count]) => ({ name, count })) } : null;
}

/** Whether an import message says only that one of the layers in `left` is not cut. */
export const isLeftLayer = (warning: string, left: LeftLayers[]): boolean => left.some(({ file, layers }) =>
  layers.some(({ name }) => {
    const [head, tail] = [`${file}: ignored `, ` geometry on layer ${JSON.stringify(name)}, colour `];
    return warning.startsWith(head) && warning.includes(tail) && warning.endsWith(': excluded by cut selection');
  }));

/** Closed outlines that were cut out of parts of another layer, though no layer name settles what is cut.
 * `shared` are layers that parts are drawn on too: keeping one of them whole would lose a part. */
export interface OtherHoles { file: string; holes: number; layers: string[]; shared: string[] }

export const otherHoles = (file: string, report: ImportReport): OtherHoles | null =>
  report.holes_from_other_layers ? { file, ...report.holes_from_other_layers } : null;

/** Colours whose closed outlines broke a part up: they were cut out of it, and the shapes inside became parts.
 * `alone` are the only outlines of the drawing that did. */
export interface SplitParts { file: string; colors: NonNullable<ImportReport['splitting_colors']>; alone: boolean }

/** A colour that parts are drawn in too has no answer here. Its outlines are in `partsInside` then, unless somebody chose the cut layers. */
export function splitParts(file: string, report: ImportReport): SplitParts | null {
  const colors = (report.splitting_colors ?? []).filter((c) => !c.shared || !report.outlines_around_parts);
  return colors.length ? { file, colors, alone: !report.outlines_around_parts && !report.holes_from_other_layers } : null;
}

/** Whether an import message says only what `found` asks about. */
export const isSplitParts = (warning: string, found: SplitParts[]): boolean => found.some(({ file, colors }) =>
  warning.startsWith(`${file}: `) && (/^closed outlines in \d+ more colours? are cut out of parts the same way$/.test(warning.slice(file.length + 2))
    || colors.some(({ color }) => new RegExp(`^\\d+ closed outlines? in colour ${color} (is|are) cut out of a part drawn in another colour, `).test(warning.slice(file.length + 2)))));

/** Shapes inside a hole of another part, which are parts of their own unless the outline around them is marking.
 * No colour or layer of its own tells that outline apart. The engine has a word that engraves such outlines, and takes
 * those that have a colour or layer too: `taken` in all. */
export const AROUND_HOLES = 'around-holes';
export type PartsInside = { file: string } & NonNullable<ImportReport['outlines_around_parts']>;
export const partsInside = (file: string, report: ImportReport): PartsInside | null =>
  report.outlines_around_parts ? { file, ...report.outlines_around_parts } : null;
/** How many outlines around parts an answer takes that engraves `names`. */
export const outlinesTaken = (report?: ImportReport, names: string[] = []): number => (names.includes(AROUND_HOLES) && report?.outlines_around_parts?.taken)
  || (report?.splitting_colors ?? []).reduce((n, c) => n + (names.includes(AROUND_HOLES) || names.includes(c.color) ? c.outlines : 0), 0);

/** Whether an import message says only what `found` asks about. */
export const isPartsInside = (warning: string, found: PartsInside[]): boolean => found.some(({ file }) =>
  warning.startsWith(`${file}: `) && /^\d+ closed shapes? \(.*\) lies? inside (a hole of another part|holes of other parts) and became /.test(warning.slice(file.length + 2)));

/** The message about them names the command line's option; here the choice has a place of its own. */
export const inApp = (warning: string) =>
  warning.replace('name "around-holes" for engraving (--engrave-layers, or engrave_layers in MCP)', 'tick “Outlines around holes” under “Layers and colours”').replace(' (--engrave-layers, or engrave_layers in MCP)', ' under “Layers and colours”');

/** Whether an import message says only what `found` asks about. */
export const isOtherHoles = (warning: string, found: OtherHoles[]): boolean => found.some(({ file }) =>
  warning.startsWith(`${file}: `) && /^\d+ closed outlines? on layers? ".* cut out of parts drawn on another layer\. /.test(warning.slice(file.length + 2)));

/** `chosen` are the file's engraving choices, as the engine's `engrave_layers`. */
export function unengraved(file: string, report: ImportReport, chosen: string[] = []): Unengraved | null {
  const entries = report.entries ?? [];
  // An SVG's own entry counts the texts on parts; a DXF's texts are only skipped.
  const texts = chosen.includes('text') ? 0 : entries.reduce((n, e) => n + (e.kind === 'svg_text' ? e.count
    : e.kind === 'skipped' && e.reason === 'not_cut_geometry' && ['TEXT', 'MTEXT'].includes(e.source.entity) ? e.count : 0), 0);
  const lines = chosen.includes('open') ? 0 : entries.reduce((n, e) => n + (e.kind === 'open_artwork' ? e.sources.length : 0), 0);
  return texts || lines ? { file, texts, lines } : null;
}

const counted = (n: number, noun: string) => (n ? `${n} ${noun}${n === 1 ? '' : 's'}` : '');
export const describe = (u: Unengraved) => [counted(u.texts, 'text'), counted(u.lines, 'open line')].filter(Boolean).join(' and ');

/** Whether an import message says only what `describe` says in fewer words. */
export function isCovered(warning: string, found: Unengraved[]): boolean {
  const u = found.find((f) => warning.startsWith(`${f.file}: `));
  if (!u) return false;
  const message = warning.slice(u.file.length + 2);
  if (/^ignored \d+ (text|TEXT|MTEXT) on layer .*: not a cut outline/.test(message) || /^\d+ text element\(s\) will be missing/.test(message)) return u.texts > 0;
  if (/^kept \d+ open path\(s\) lying on part outlines/.test(message)) return u.lines > 0;
  // Other marks, such as filled shapes, are not in the short sentence.
  const kept = /^(\d+) drawing element\(s\) .*; DXF exports leave out (\d+) of them[^;]*$/.exec(message);
  return !!kept && Number(kept[2]) <= u.texts + u.lines;
}

const ENGRAVED = /^([\s\S]+): (\d+) open path\(s\) lying on part outlines are engraved, not cut\./;
export const isEngravedLines = (warning: string) => ENGRAVED.test(warning);
/** One sentence for all drawings whose open lines are engraved. A hole with a gap is one of them, so it must be seen. */
export function engravedLines(warnings: string[]): string | null {
  const files = warnings.flatMap((w) => { const found = ENGRAVED.exec(w); return found ? [`${found[1]} (${found[2]})`] : []; });
  return files.length ? `Open lines on parts are engraved, not cut: ${files.join(', ')}. Close them in the drawing if they should be cut.` : null;
}

/** The lines a part engraves: path data, and the matrix to mm in the part's frame, Y up. */
export function engravedPaths(part: LibraryPart): { d: string; matrix: [number, number, number, number, number, number] }[] {
  return (part.artwork?.elements ?? []).flatMap((e) => {
    const d = e.layer ? /^<path d="([^"]*)"/.exec(e.svg)?.[1] : undefined;
    return d ? [{ d, matrix: e.transform }] : [];
  });
}
