import { sheetNumber, stockOf } from './sheets.js';
import type { Layout, Library, NestRequest } from './types.js';

/** What a new project is called until someone names it. */
export const UNTITLED = 'Untitled project';

/** The project's name as the start of a file name, or `fallback` while it has none. Every job has a sheet 1,
 * and browsers save them all in one folder. */
export function fileStem(project: string, fallback: string): string {
  const safe = project.trim().replace(/[^\p{L}\p{N}_.-]+/gu, '_').replace(/^[_.]+|[_.]+$/g, '');
  return safe && project.trim() !== UNTITLED ? safe : fallback;
}

/** The same for a job with several boards: every board has a sheet 1 of its own. */
export const boardStem = (project: string, board: string | undefined, fallback = ''): string =>
  [fileStem(project, ''), board ? fileStem(board, '') : ''].filter(Boolean).join('-') || fallback;

/** A sheet's file has the number that the page and the job sheet give it. For a LightBurn project the name starts with
 * the project's, as the native exporter has it. */
export function exportFilename(library: Library, layout: Layout, sheet: string, format: 'svg' | 'dxf' | 'lbrn2'): string {
  if (!library.lightburn) return `sheet-${sheetNumber(layout, sheet)}.${format}`;
  const basename = library.lightburn.file.split(/[\\/]/).pop() || 'project';
  const stem = basename.replace(/\.[^.]*$/, '');
  const safe = Array.from(stem).map(c => /[a-zA-Z0-9_-]/.test(c) ? c : '-').join('');
  return `${safe}-sheet-${sheetNumber(layout, sheet)}${format === 'lbrn2' ? '' : '-cuts'}.${format}`;
}

/** Whether the cut files of a sheet show the sheet itself, on the layer SHEET: a hide or a leftover is laid under its outline. */
export const showsOutline = (request: NestRequest, layout: Layout, sheet: string): boolean => !!stockOf(request, layout, sheet).outline_mm?.length;
