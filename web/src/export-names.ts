import type { Board, Library } from './types.js';

/** What a new project is called until someone names it. */
export const UNTITLED = 'Untitled project';

/** The project's name as the start of a file name, or `fallback` while it has none. Every job has a sheet-0,
 * and browsers save them all in one folder. */
export function fileStem(project: string, fallback: string): string {
  const safe = project.trim().replace(/[^\p{L}\p{M}\p{N}_.-]+/gu, '_').replace(/^[_.]+|[_.]+$/g, '');
  return safe && project.trim() !== UNTITLED ? safe : fallback;
}

/** The same for each board of a job, by its label: every board has a sheet-0 of its own. Layers such as "6 mm" and "6_MM"
 * are one file name to Windows, so the later one has a number in it, whichever board is on screen. */
export function boardStems(project: string, labels: string[]): Map<string, string> {
  const stems = new Map<string, string>();
  const taken = new Set<string>();
  for (const label of [...labels].sort()) {
    const name = [fileStem(project, ''), fileStem(label, 'board')].filter(Boolean).join('-');
    let stem = name;
    for (let n = 2; taken.has(stem.toLowerCase()); n++) stem = `${name}-${n}`;
    taken.add(stem.toLowerCase());
    stems.set(label, stem);
  }
  return stems;
}

/** Whether a board has a layout that can be cut, so that its sheets are in the ZIP of the job. */
export const isNested = ({ result }: Pick<Board, 'result'>): boolean => !!result?.validation.valid;

/** A sheet's file has the sheet's own id, which stays with it when others are cut, added or gone. Up to v0.7.0 the files of
 * a LightBurn project counted the sheets, "name-sheet-1" for sheet-0. The "_" tells these names apart, so that no sheet
 * gets the name of a file that was cut then. The name keeps the letters and marks of every script: only ASCII signs, spaces
 * and control characters become dashes. The engine's `lightburn_filename` gives the same. */
export function exportFilename(library: Library, sheet: string, format: 'svg' | 'dxf' | 'lbrn2'): string {
  if (!library.lightburn) return `${sheet}.${format}`;
  const basename = library.lightburn.file.split(/[\\/]/).pop() || 'project';
  const stem = basename.replace(/\.[^.]*$/, '');
  // A layout from elsewhere can have ids with signs that a file name cannot.
  const [name, id] = [stem, sheet].map((s) => s.replace(/(?![\w-])[\0-\x7f]|[\p{White_Space}\p{Cc}\xad\u061c\u180e\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufeff]/gu, '-'));
  return `${name}_${id}${format === 'lbrn2' ? '' : '-cuts'}.${format}`;
}
