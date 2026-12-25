import { keptLayout, keysOn } from './edit.js';
import { boardStem, exportFilename, UNTITLED } from './export-names.js';
import type { JobSheetOptions, Layout, Library, NestRequest, Project } from './types.js';
import type { Unit } from './units.js';

// The job sheet is the engine's: the page for the workshop, with the number on every piece (`job_sheet`). Here is what it is made from.

/** A layout with its drawings and what was asked for: what the files and the papers of one material are made from. */
export type Printed = Pick<Project, 'name' | 'board' | 'request' | 'cutSheets'> & { library: Library; layout: Layout };

/** The cut files of a sheet, with the names that the download gives them. A sheet that is already cut has none. */
export function sheetFiles({ name, board, library, request, layout, cutSheets }: Printed, sheet: string): { name: string; format: 'svg' | 'dxf' | 'lbrn2' }[] {
  if (cutSheets?.includes(sheet)) return [];
  const formats = library.lightburn ? (request.lead_in ? ['lbrn2', 'svg', 'dxf'] as const : ['lbrn2'] as const) : ['svg', 'dxf'] as const;
  // The project's name in front, as in single downloads: two jobs both have a sheet 1. LightBurn's own names start with their project's.
  const stem = library.lightburn ? '' : boardStem(name, board);
  return formats.map((format) => ({ format, name: `${stem && `${stem}-`}${exportFilename(library, layout, sheet, format)}` }));
}

/** "Lund-sheet-1.svg or .dxf": the files of a sheet have one line on its page. */
const inShort = (files: { name: string }[]) => files.map(({ name }, i) => {
  const stem = (n: string) => n.slice(0, n.lastIndexOf('.'));
  return i && stem(files[i - 1].name) === stem(name) ? name.slice(stem(name).length) : name;
});

/** The sheet sizes with an outline under their own names in place of their ids: what the engine says of such an outline has its id. */
function withOutlinesNamed(request: NestRequest, layout: Layout): [NestRequest, Layout] {
  const called = new Map<string | undefined, string>();
  request.sheets.forEach(({ id, name, outline_mm }, i) => {
    if (id && outline_mm?.length) called.set(id, name?.trim() && ![...called.values()].includes(name.trim()) ? name.trim() : `sheet size ${i + 1}`);
  });
  if (!called.size) return [request, layout];
  return [{ ...request, sheets: request.sheets.map((s) => ({ ...s, id: called.get(s.id) ?? s.id })) },
    { ...layout, sheets: layout.sheets.map((s) => ({ ...s, stock_id: called.get(s.stock_id) ?? s.stock_id })) }];
}

/** What the engine makes the job sheet from: the title, which sheets are done, the unit, and the files that belong to each sheet. */
export function jobSheetOf(printed: Printed, unit: Unit): { request: NestRequest; layout: Layout; options: JobSheetOptions } {
  const { name, board, cutSheets = [] } = printed;
  const [request, layout] = withOutlinesNamed(printed.request, printed.layout);
  const title = [name.trim() === UNTITLED ? '' : name.trim(), board].filter(Boolean).join(' · ');
  const cut = new Set(cutSheets);
  return {
    request: { ...request, ...(title ? { name: title } : {}),
      // The engine wants to know where the pieces of a finished sheet are.
      ...(cut.size ? { cut_sheets: cutSheets, keep: keptLayout(layout, new Set(keysOn(layout, cut))) } : {}) },
    layout,
    options: { unit, files: Object.fromEntries(layout.sheets.map(({ id }) => [id, inShort(sheetFiles(printed, id))])) },
  };
}
