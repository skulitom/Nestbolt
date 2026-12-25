import type { LibraryPart, PartName, RequestSheet } from './types.js';

// What the page calls a part: its number and its name, alike on the screen, on paper and on the pieces. The engine finds
// both (`use-names.ts`); here is how they are written.

/** A name for a sentence, which a very long one would drown: as the engine shortens it. */
function brief(name: string): string {
  const letters = [...name];
  return letters.length > 60 ? `${letters.slice(0, 60).join('').trimEnd()}…` : name;
}

/** "3 Side panel" */
export const inWords = ({ number, name }: Pick<PartName, 'number' | 'name'>) => `${number} ${brief(name)}`.trimEnd();

/** Whether a part has a name of its own. Without one it is called after its file and its place in there, which says no more
 * than its number does. */
export const hasOwnName = ({ id, source }: LibraryPart, name: string) => name !== id || !/\.(svg|dxf|lbrn2?)#/i.test(source);

const escaped = (text: string) => text.replace(/[\\^$.*+?()[\]{}|]/g, '\\$&');

/** A message of the engine, which knows a sheet size by its id, with what the page calls it: “Door panel”, or "sheet size 2". */
export const withSizes = (message: string, sheets: Pick<RequestSheet, 'id' | 'name'>[]) => message.replace(/\bsheet-type-\d+\b/g, (id) => {
  const at = sheets.findIndex((s) => s.id === id);
  const name = sheets[at]?.name?.trim();
  return name ? `“${name}”` : at < 0 ? id : `sheet size ${at + 1}`;
});

/** A message of the engine, which knows parts by their ids, with their numbers and names in place of them. */
export function withNames(message: string, names: PartName[]): string {
  // An id such as "12" cannot be told from a number.
  const known = new Map(names.filter(({ id }) => id.length > 2 && /\p{L}/u.test(id)).map((n) => [n.id, n]));
  if (![...known.keys()].some((id) => message.includes(id))) return message;
  const ids = [...known.keys()].sort((a, b) => b.length - a.length).map(escaped).join('|');
  return message.replace(new RegExp(`(\\d+ ×)?(^|[^\\p{L}\\p{N}_-])(${ids})(?:#(\\d+))?(?![\\p{L}\\p{N}_-])`, 'gu'),
    (_, copies: string | undefined, before: string, id: string, copy: string | undefined) => (
      // "2 × 3 Side" would read as a size.
      `${copies ?? ''}${before}${copies ? brief(known.get(id)!.name) : inWords(known.get(id)!)}${copy ? ` #${Number(copy) + 1}` : ''}`));
}
