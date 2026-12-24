import type { Board, Library, LibraryPart, NestRequest, RequestPart } from './types.js';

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

type Part = Pick<Board, 'at' | 'library' | 'request'>;

/** All parts of all boards together again, with the sheets and settings of `first`. */
export function joinBoards(first: Part, others: Part[]): { library: Library; request: NestRequest } {
  const all = [first, ...others].sort((a, b) => a.at - b.at);
  const parts = new Map(all.flatMap((b) => (b.library?.parts ?? []).map((p) => [p.id, p] as const)));
  const wanted = new Map<string, RequestPart>();
  // A parts list can ask for one drawing in several materials.
  for (const p of all.flatMap((b) => b.request.parts)) {
    wanted.set(p.id, { ...p, quantity: p.quantity + (wanted.get(p.id)?.quantity ?? 0) });
  }
  const by = <T>(key: (item: T) => string, items: T[]) => [...new Map(items.map((i) => [key(i), i] as const)).values()];
  const libraries = all.flatMap((b) => b.library ?? []);
  return {
    library: { ...libraries[0], parts: [...parts.values()], warnings: [...new Set(libraries.flatMap((l) => l.warnings))],
      imports: by((i) => i.file, libraries.flatMap((l) => l.imports ?? [])),
      sheet_outlines: by((s) => s.id, libraries.flatMap((l) => l.sheet_outlines ?? [])) },
    request: { ...first.request, parts: [...wanted.values()] },
  };
}
