import type { ImportReport, Layout, Library, LibraryPart } from './types.js';

/** What a drawing has on its parts that is neither cut nor chosen for engraving, so that DXF files miss it. */
export interface Unengraved { file: string; texts: number; lines: number }

/** Layers that were not taken as cut outlines, such as pockets and drilling, with their number of shapes. */
export interface LeftLayers { file: string; layers: { name: string; count: number }[] }

/** Null once someone has chosen the cut layers or colours: what is left out then is their choice. */
export function leftLayers(file: string, report: ImportReport,
  choice: { layers?: string[]; colors?: string[]; sheetLayers?: string[]; engraveLayers?: string[] } = {}): LeftLayers | null {
  if (choice.layers || choice.colors) return null;
  const used = new Set([...(choice.engraveLayers ?? []), ...(choice.sheetLayers ?? [])]);
  // Nestbolt writes its own lines on the last five, and a layer that is cut in part has one use already.
  const cut = new Set((report.layers ?? []).filter((l) => l.selected_entities > 0).map((l) => l.name));
  const counts = new Map<string, number>();
  for (const e of report.entries ?? []) {
    if (e.kind !== 'not_selected' || !e.layer || used.has(e.layer) || cut.has(e.layer)
      || ['CUT', 'COMMON', 'LEADIN', 'SHEET'].includes(e.layer.toUpperCase())) continue;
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

/** Path data, and the matrix to mm in the part's frame, Y up. A shape that is filled has its colour and its rule. */
export interface ArtworkPath { d: string; matrix: [number, number, number, number, number, number]; fill?: string; rule?: 'evenodd' }

/** The lines a part engraves on layers of its own. */
export function engravedPaths(part: LibraryPart): ArtworkPath[] {
  return (part.artwork?.elements ?? []).flatMap((e) => {
    const d = e.layer ? /^<path d="([^"]*)"/.exec(e.svg)?.[1] : undefined;
    return d ? [{ d, matrix: e.transform }] : [];
  });
}

/** How long these take to draw: a letter counts about 2, and a photo that was traced many thousands. */
const weight = (paths: ArtworkPath[]) => paths.reduce((sum, { d }) => sum + 1 + d.length / 500, 0);
const known = new WeakMap<LibraryPart, ArtworkPath[]>();

/** What can be seen on a part: also what only SVG files carry, such as a name whose letters are filled. */
export function artworkPaths(part: LibraryPart): ArtworkPath[] {
  const before = known.get(part);
  if (before) return before;
  const only = (part.artwork?.elements ?? []).flatMap(({ svg, layer, transform }): ArtworkPath[] => {
    const [, d, rest] = (layer ? null : /^<path d="([^"]*)"([^<]*)/.exec(svg)) ?? [];
    if (!d) return [];
    const said = (key: string) => new RegExp(`\\s${key}="([^"]*)"`).exec(rest)?.[1];
    const [fill, color] = [said('fill') ?? 'black', said('color') ?? 'black'].map((c) => (/^(#[0-9a-f]{3,8}|[a-z]+|rgba?\([\d\s.,%]+\))$/i.test(c) ? c : 'black'));
    if (fill === 'none' || Number(said('fill-opacity')) === 0) return [{ d, matrix: transform }];
    return [{ d, matrix: transform, fill: fill === 'currentColor' ? color : fill, ...(said('fill-rule') === 'evenodd' ? { rule: 'evenodd' } : {}) }];
  });
  const paths = [...engravedPaths(part), ...(weight(only) > 2_000 ? [] : only)];
  known.set(part, paths);
  return paths;
}

/** What is drawn on the pieces of a layout: where so many copies carry so much that the page would be slow, only what is engraved on layers of its own. */
export function artworkIn(library: Library, { placements }: Layout): typeof artworkPaths {
  const each = new Map(library.parts.map((p) => [p.id, weight(artworkPaths(p))]));
  return placements.reduce((sum, p) => sum + (each.get(p.part_id) ?? 0), 0) > 25_000 ? engravedPaths : artworkPaths;
}
