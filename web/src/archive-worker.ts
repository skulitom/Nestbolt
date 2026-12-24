import init, { export_sheet } from './pkg/nestbolt_wasm.js';
import { forFiles } from './curves';
import { boardStem, exportFilename } from './export-names';
import type { Project } from './types';
import { ZipBuilder } from './zip';

// Generate checked cutting files, encode them and assemble the download here.
// Only the immutable finished Blob crosses back to the main thread. Each text
// export can be collected after add(), instead of retaining all exports at once.
self.onmessage = async (event: MessageEvent<{ project: Project; includeProject: boolean }>) => {
  try {
    const { project, includeProject } = event.data;
    const { library, request, result } = project;
    const archive = new ZipBuilder();
    if (includeProject) {
      archive.add('project.json', JSON.stringify(project, null, 1));
      if (result) archive.add('layout.json', JSON.stringify(result.layout, null, 1));
    }
    if (library && result) {
      await init();
      const lib = JSON.stringify(library), req = JSON.stringify(forFiles(request, project.dxfArcs)), layout = JSON.stringify(result.layout);
      const formats: ('svg' | 'dxf' | 'lbrn2')[] = library.lightburn
        ? (request.lead_in ? ['lbrn2', 'svg', 'dxf'] : ['lbrn2']) : ['svg', 'dxf'];
      // A second file for a sheet that is already cut would invite cutting it twice.
      const sheets = result.layout.sheets.filter((s) => !project.cutSheets?.includes(s.id));
      if (!sheets.length && !includeProject) throw new Error('Every sheet is marked as already cut, so there is nothing to download.');
      // The project's name in front, as in single downloads: two jobs both have a sheet-0.
      const stem = library.lightburn ? '' : boardStem(project.name, project.board);
      for (const sheet of sheets) for (const format of formats) {
        archive.add(`sheets/${stem && `${stem}-`}${exportFilename(library, result.layout, sheet.id, format)}`,
          export_sheet(lib, req, layout, sheet.id, format, format === 'lbrn2' ? (project.lightburnOutline ?? true) : !!project.sheetMarks));
      }
    } else if (!includeProject) {
      throw new Error('No completed layout to export.');
    }
    self.postMessage({ type: 'done', value: archive.finish() });
  } catch (error) {
    self.postMessage({ type: 'error', message: String(error) });
  }
};
