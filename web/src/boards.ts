import { partSize } from './fit';
import { partGeometry } from './types';
import { lengthText } from './units';
import type { Unit } from './units';
import type { Board, Library, LibraryPart, NamedSize, NestRequest, NewerDrawing, Point, RequestPart } from './types';

/** The layer that a part's outline is drawn on, from its source: `<file>#<layer>:<entity>`. */
export const layerOf = (part: LibraryPart): string => part.source.split('#')[1]?.split(':')[0] ?? '';

/** The cut layers that parts come from, in the order of the parts; empty with fewer than two, where there is nothing to
 * split, and when a part's layer is unknown. */
export function cutLayers(library: Library | null): { layer: string; parts: number }[] {
  if (!library || library.lightburn) return [];
  const known = new Set((library.imports ?? []).flatMap(({ report }) => (report.layers ?? []).map((l) => l.name)));
  const counts = new Map<string, number>();
  for (const part of library.parts) {
    const layer = layerOf(part);
    if (!known.has(layer)) return [];
    counts.set(layer, (counts.get(layer) ?? 0) + 1);
  }
  return counts.size > 1 ? [...counts].map(([layer, parts]) => ({ layer, parts })) : [];
}

/** One board per cut layer: its parts, and the sheets and settings as they are now. */
export function splitBoards(library: Library, request: NestRequest): Board[] {
  return cutLayers(library).map(({ layer }, at) => {
    const parts = library.parts.filter((p) => layerOf(p) === layer);
    const ids = new Set(parts.map((p) => p.id));
    return { label: layer, at, fresh: true, library: { ...library, parts },
      request: { ...request, parts: request.parts.filter((p) => ids.has(p.id)) }, result: null };
  });
}

const isFrom = (part: LibraryPart, file: string) => part.source.startsWith(`${file}#`);
const isMirrored = (id: string) => id.endsWith('-mirrored');

/** A part's file, layer and outline, wherever it is in the drawing. They tell the parts of two versions of a drawing apart,
 * where ids cannot: those only count the parts of one version. */
const drawn = (part: LibraryPart): string => {
  const [x0, y0] = part.bounds_mm;
  const ring = (points: Point[]) => points.map(([x, y]) => [Math.round((x - x0) * 1e4), Math.round((y - y0) * 1e4)]);
  return JSON.stringify([part.source.split('#')[0], layerOf(part), partGeometry(part).map((p) => [ring(p.outer), p.holes.map(ring)])]);
};

/** For the parts of a drawing imported again, the id each had before: that of the same outline, or else its own. */
export function earlierIds(parts: LibraryPart[], before: LibraryPart[]): Map<string, string> {
  const left = new Map(before.map((p) => [p.id, drawn(p)]));
  const now = parts.map((p) => [p.id, drawn(p)] as const);
  const found = new Map<string, string>();
  const take = (match: (id: string, outline: string) => string | undefined) => now.forEach(([id, outline]) => {
    const was = found.has(id) ? undefined : match(id, outline);
    if (was !== undefined) { found.set(id, was); left.delete(was); }
  });
  take((id, outline) => (left.get(id) === outline ? id : undefined));
  take((_, outline) => [...left].find(([, o]) => o === outline)?.[0]);
  take((id) => (left.has(id) ? id : undefined));
  return found;
}

const onLayer = (board: Board, file: string, layer: string) =>
  !!board.library?.parts.some((p) => isFrom(p, file) && layerOf(p) === layer);
const has = (board: Board, file: string) => !!board.library?.imports?.some((i) => i.file === file);

/** The parts of `file` that the board it is imported on takes: those on its layer, on a layer that it had from this drawing
 * before, and on a layer that no other board with this drawing is for. Such layers are `stray` when no board had them. */
export function partsFor(here: Board, others: Board[], file: string, parts: LibraryPart[]): { parts: LibraryPart[]; stray: LibraryPart[] } {
  const own = (layer: string) => layer === here.label || onLayer(here, file, layer);
  const all = [here, ...others];
  const taken = parts.filter((p) => own(layerOf(p)) || !others.some((b) => b.label === layerOf(p) && has(b, file)));
  return { parts: taken, stray: all.some((b) => has(b, file))
    ? taken.filter((p) => !own(layerOf(p)) && !others.some((b) => onLayer(b, file, layerOf(p)))) : [] };
}

/** A board after its drawings were imported again on another one: it keeps its parts, and what differs in the newer
 * versions is noted with its imports. */
export function withNewer<B extends Board>(board: B, imported: Library): B {
  const { library } = board;
  if (!library?.imports) return board;
  const without = (parts: LibraryPart[], those: LibraryPart[]): NamedSize[] => {
    const rest = those.map(drawn);
    return parts.filter((p) => { const at = rest.indexOf(drawn(p)); if (at >= 0) rest.splice(at, 1); return at < 0; })
      .map((p) => ({ id: p.id, size_mm: partSize(p) }));
  };
  const imports = library.imports.map((i) => {
    if (!imported.imports?.some(({ file }) => file === i.file)) return i;
    const had = library.parts.filter((p) => isFrom(p, i.file) && !isMirrored(p.id));
    const now = imported.parts.filter((p) => isFrom(p, i.file) && (layerOf(p) === board.label || onLayer(board, i.file, layerOf(p))));
    return { ...i, newer: [{ board: board.label, added: without(now, had), gone: without(had, now) }] };
  });
  return { ...board, library: { ...library, imports } };
}

/** The boards that a newer version of a drawing changes, for each drawing. */
export type Outdated = NewerDrawing & { file: string };
export const outdated = (libraries: (Library | null)[]): Outdated[] =>
  libraries.flatMap((l) => l?.imports ?? []).flatMap(({ file, newer }) => (newer ?? []).map((n) => ({ file, ...n })))
    .filter((n, i, all) => (n.added.length || n.gone.length) && all.findIndex((m) => m.file === n.file && m.board === n.board) === i);

/** "boards-2 (17 × 20 mm)", for up to eight parts. */
export const namedSizes = (parts: NamedSize[], unit: Unit): string => {
  const names = parts.slice(0, 8).map(({ id, size_mm: [w, h] }) => `${id} (${[w, h].map((mm) => Number(lengthText(mm, unit, 1))).join(' × ')} ${unit})`);
  return parts.length > 8 ? `${names.join(', ')} and ${parts.length - 8} more` : names.join(', ').replace(/, ([^,]*)$/, ' and $1');
};
/** "boards-2 (17 × 20 mm) is new, and boards-3 (60 × 50 mm) is gone" */
export const changesText = ({ added, gone }: Outdated, unit: Unit): string => [[added, 'new'] as const, [gone, 'gone'] as const]
  .flatMap(([parts, what]) => (parts.length ? `${namedSizes(parts, unit)} ${parts.length === 1 ? 'is' : 'are'} ${what}` : [])).join(', and ');

/** All parts of all boards together again, with the sheets and settings of `first`. Every part on a board's list stays:
 * two boards can use one id for different parts, once a drawing was imported again on one of them. */
export function joinBoards(first: Board, others: Board[]): { library: Library; request: NestRequest } {
  const all = [first, ...others].sort((a, b) => a.at - b.at);
  const libraries = all.flatMap((b) => b.library ?? []);
  const parts = new Map<string, LibraryPart>();
  const wanted = new Map<string, RequestPart>();
  const taken = new Set(libraries.flatMap((l) => l.parts.map((p) => p.id)));
  const unused = (id: string): string => {
    const [, stem, mirrored = ''] = /^(.*?)(?:-\d+)?(-mirrored)?$/.exec(id)!;
    let n = 1;
    while (taken.has(`${stem}-${n}`) || taken.has(`${stem}-${n}-mirrored`)) n++;
    taken.add(`${stem}-${n}${mirrored}`);
    return `${stem}-${n}${mirrored}`;
  };
  for (const { library, request } of all) {
    const ids = new Map<string, string>();
    for (const part of library?.parts ?? []) {
      const there = parts.get(part.id);
      const original = isMirrored(part.id) ? part.id.slice(0, -'-mirrored'.length) : part.id;
      // A mirrored copy is named after its original.
      const id = original !== part.id && (ids.get(original) ?? original) !== original
        ? `${ids.get(original)}-mirrored`
        : there && drawn(there) !== drawn(part) ? unused(part.id) : part.id;
      ids.set(part.id, id);
      if (!parts.has(id)) parts.set(id, { ...part, id });
    }
    for (const asked of request.parts) {
      const id = ids.get(asked.id) ?? asked.id;
      const there = wanted.get(id);
      const settings = ({ rotations, allow_mirror, priority }: RequestPart) => JSON.stringify([rotations, allow_mirror, priority]);
      if (!there) wanted.set(id, { ...asked, id });
      // One part on two boards: as many as on both, on two lines when their settings differ.
      else if (settings(there) === settings(asked)) wanted.set(id, { ...there, quantity: there.quantity + asked.quantity });
      else {
        const second = unused(id);
        parts.set(second, { ...parts.get(id)!, id: second });
        wanted.set(second, { ...asked, id: second });
      }
    }
  }
  // What is said of a drawing comes from the board that has its newest version.
  const newest = new Map<string, Library>();
  for (const l of libraries) for (const { file, newer } of l.imports ?? []) if (!newer || !newest.has(file)) newest.set(file, l);
  const files = [...newest];
  const imports = files.map(([file, l]) => {
    const newer = outdated(libraries).filter((n) => n.file === file).map(({ file: _, ...n }) => n);
    return { file, report: l.imports!.find((i) => i.file === file)!.report, ...(newer.length ? { newer } : {}) };
  });
  const isOf = (file: string, warning: string) => warning.startsWith(`${file}:`);
  return {
    library: { ...libraries[0], parts: [...parts.values()], imports,
      warnings: [...new Set(libraries.flatMap((l) => l.warnings.filter((w) => files.every(([file, of]) => of === l || !isOf(file, w)))))],
      sheet_outlines: files.flatMap(([file, l]) => (l.sheet_outlines ?? []).filter((s) => s.source.startsWith(`${file}#`))) },
    request: { ...first.request, parts: [...wanted.values()] },
  };
}
