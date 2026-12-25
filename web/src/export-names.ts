import { stockOf } from './sheets.js';
import type { Layout, Library, NestRequest } from './types.js';

/** What a new project is called until someone names it. */
export const UNTITLED = 'Untitled project';

/** The project's name as the start of a file name, or `fallback` while it has none. Every job has a sheet-0,
 * and browsers save them all in one folder. */
export function fileStem(project: string, fallback: string): string {
  const safe = project.trim().replace(/[^\p{L}\p{N}_.-]+/gu, '_').replace(/^[_.]+|[_.]+$/g, '');
  return safe && project.trim() !== UNTITLED ? safe : fallback;
}

/** The same for a job with several boards: every board has a sheet-0 of its own. */
export const boardStem = (project: string, board: string | undefined, fallback = ''): string =>
  [fileStem(project, ''), board ? fileStem(board, '') : ''].filter(Boolean).join('-') || fallback;

/** Same source-stem and sheet-order naming as the native preserving exporter. */
export function exportFilename(library: Library, layout: Layout, sheet: string, format: 'svg' | 'dxf' | 'lbrn2'): string {
  if (!library.lightburn) return `${sheet}.${format}`;
  const basename = library.lightburn.file.split(/[\\/]/).pop() || 'project';
  const stem = basename.replace(/\.[^.]*$/, '');
  const safe = Array.from(stem).map(c => /[a-zA-Z0-9_-]/.test(c) ? c : '-').join('');
  return `${safe}-sheet-${layout.sheets.findIndex(s => s.id === sheet) + 1}${format === 'lbrn2' ? '' : '-cuts'}.${format}`;
}

/** Whether the cut files of a sheet show the sheet itself, on the layer SHEET: a hide or a leftover is laid under its outline. */
export const showsOutline = (request: NestRequest, layout: Layout, sheet: string): boolean => !!stockOf(request, layout, sheet).outline_mm?.length;
