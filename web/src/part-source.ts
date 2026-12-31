import type { Library, LibraryPart } from './types.js';

/** A source is <filename>#<element or layer:entity>. Either side can itself contain a #. */
export function drawingName(part: Pick<LibraryPart, 'source' | 'id'>, library?: Library | null): string {
  if (library?.lightburn) return library.lightburn.file;
  const { source } = part;
  const first = source.indexOf('#');
  if (first < 0) return source;
  if (source.indexOf('#', first + 1) < 0) return source.slice(0, first);

  // Prefer a reported filename, including when one drawing's name starts with another's.
  let match = '';
  for (const { file } of library?.imports ?? []) {
    if (file.length > match.length && source.startsWith(file + '#')) match = file;
  }
  if (match) return match;

  // During a reimport the old and new parts are compared outside either library.
  const stem = part.id.replace(/-\d+(-mirrored)?$/, '');
  const extension = source.startsWith(stem) && /^\.(?:dxf|svg|lbrn2?)#/i.exec(source.slice(stem.length));
  if (extension) return source.slice(0, stem.length + extension[0].length - 1);
  return /^(.+?\.(?:dxf|svg|lbrn2?))#/i.exec(source)?.[1] ?? source.slice(0, first);
}

/** The text that names a part in its DXF drawing. It tells two versions of a drawing apart, unlike a group's name in an SVG,
 * which a program can give anew at every export. */
export const nameTag = (part: LibraryPart): string | undefined => (/\.svg$/i.test(drawingName(part)) ? undefined : part.label);

export function layerOf(part: LibraryPart): string {
  return part.source.slice(drawingName(part).length + 1).split(':', 1)[0];
}
