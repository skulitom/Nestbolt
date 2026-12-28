import init, { export_sheet } from './pkg/nestbolt_wasm.js';
import { forFiles } from './curves';
import { boardStems, exportFilename, fileStem, isNested } from './export-names';
import type { Project } from './types';
import { ZipBuilder } from './zip';
import { designsFor, projectBoards, reviewOrder } from './order';

// Generate checked cutting files, encode them and assemble the download here.
// Only the immutable finished Blob crosses back to the main thread. Each text
// export can be collected after add(), instead of retaining all exports at once.
self.onmessage = async (event: MessageEvent<{ project: Project; includeProject: boolean; allowPartial: boolean }>) => {
  try {
    const { project, includeProject } = event.data;
    const { library, request, result } = project;
    const archive = new ZipBuilder();
    if (includeProject) {
      archive.add('project.json', JSON.stringify(project, null, 1));
      if (result) archive.add('layout.json', JSON.stringify(result.layout, null, 1));
    }
    if (project.order) {
      const review = reviewOrder(designsFor(projectBoards(project)), project.order);
      if (review.issues.length || (review.unplaced && !event.data.allowPartial)) {
        if (!includeProject) throw new Error('Check the order before downloading cutting files.');
        // A project in progress is always portable, including while a drawing is missing.
        self.postMessage({ type: 'done', value: archive.finish() });
        return;
      }
    }
    // The board on screen, or the job where it has none, then the other boards that are nested.
    const nested = [...(library && result ? [{ library, request, result, cutSheets: project.cutSheets, label: project.board }] : []),
      ...(project.boards ?? []).flatMap((b) => (b.library && isNested(b) ? [{ ...b, library: b.library, result: b.result! }] : []))];
    if (!nested.length && !includeProject) throw new Error('No completed layout to export.');
    if (nested.length) await init();
    // The project's name in front, as in single downloads: two jobs both have a sheet-0.
    const stems = boardStems(project.name, project.board === undefined ? [] : [project.board, ...(project.boards ?? []).map((b) => b.label)]);
    let files = 0;
    for (const { library, request, result, cutSheets, label } of nested) {
      const lib = JSON.stringify(library), req = JSON.stringify(forFiles(request, project)), layout = JSON.stringify(result.layout);
      const formats: ('svg' | 'dxf' | 'lbrn2')[] = library.lightburn
        ? (request.lead_in ? ['lbrn2', 'svg', 'dxf'] : ['lbrn2']) : ['svg', 'dxf'];
      const stem = library.lightburn ? '' : stems.get(label ?? '') ?? fileStem(project.name, '');
      // A second file for a sheet that is already cut would invite cutting it twice.
      for (const sheet of result.layout.sheets.filter((s) => !cutSheets?.includes(s.id))) for (const format of formats) {
        let file: string;
        try {
          file = export_sheet(lib, req, layout, sheet.id, format, format === 'lbrn2' ? (project.lightburnOutline ?? true) : !!project.sheetMarks);
        } catch (error) { throw label ? new Error(`board ${label}: ${String(error).replace(/^Error: /, '')}`) : error; }
        archive.add(`sheets/${stem && `${stem}-`}${exportFilename(library, result.layout, sheet.id, format)}`, file);
        files++;
      }
    }
    if (!files && !includeProject) throw new Error('Every sheet is marked as already cut, so there is nothing to download.');
    self.postMessage({ type: 'done', value: archive.finish() });
  } catch (error) {
    self.postMessage({ type: 'error', message: String(error) });
  }
};
