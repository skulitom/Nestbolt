import init, { export_sheet, job_sheet, parts_csv } from './pkg/nestbolt_wasm.js';
import { showsOutline } from './export-names';
import { jobSheetOf, sheetFiles } from './job-sheet';
import type { Project } from './types';
import type { Unit } from './units';
import { ZipBuilder } from './zip';

// Generate checked cutting files, encode them and assemble the download here.
// Only the immutable finished Blob crosses back to the main thread. Each text
// export can be collected after add(), instead of retaining all exports at once.
self.onmessage = async (event: MessageEvent<{ project: Project; includeProject: boolean; unit: Unit }>) => {
  try {
    const { project, includeProject, unit } = event.data;
    const { library, request, result } = project;
    const archive = new ZipBuilder();
    if (includeProject) {
      archive.add('project.json', JSON.stringify(project, null, 1));
      if (result) archive.add('layout.json', JSON.stringify(result.layout, null, 1));
    }
    if (library && result) {
      await init();
      const lib = JSON.stringify(library), req = JSON.stringify(request), layout = JSON.stringify(result.layout);
      const printed = { ...project, library, layout: result.layout };
      // A second file for a sheet that is already cut would invite cutting it twice.
      const sheets = result.layout.sheets.filter((s) => !project.cutSheets?.includes(s.id));
      if (!sheets.length && !includeProject) throw new Error('Every sheet is marked as already cut, so there is nothing to download.');
      for (const { id } of sheets) for (const { name, format } of sheetFiles(printed, id)) {
        archive.add(`sheets/${name}`, export_sheet(lib, req, layout, id, format, format === 'lbrn2' ? (project.lightburnOutline ?? true) : showsOutline(request, result.layout, id)));
      }
      // The papers for the workshop go with the files for the machine. A project's own file does without: it opens here again.
      if (!includeProject) {
        const paper = jobSheetOf(printed, unit);
        archive.add('job-sheet.html', job_sheet(lib, JSON.stringify(paper.request), JSON.stringify(paper.layout), JSON.stringify(paper.options)));
        // A spreadsheet reads 1,5 where people here write it so.
        const comma = new Intl.NumberFormat().format(1.5).includes(',');
        archive.add('parts.csv', parts_csv(lib, req, layout, comma));
      }
    } else if (!includeProject) {
      throw new Error('No completed layout to export.');
    }
    self.postMessage({ type: 'done', value: archive.finish() });
  } catch (error) {
    self.postMessage({ type: 'error', message: String(error) });
  }
};
