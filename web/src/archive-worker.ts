import init, { export_sheet } from './pkg/nestbolt_wasm.js';
import { forFiles } from './curves';
import { countsCsv, cuttingCsv, cuttingFiles, cuttingList, drawingNote } from './cutting-list';
import { drawingChecks } from './drawing-checks';
import type { Project } from './types';
import { ZipBuilder } from './zip';
import { CheckArchive, type CheckSource } from './check-archive';
import { designsFor, projectBoards, reviewOrder } from './order';

// Regenerate the same cutting files for downloads and comparisons. Each text
// export can be collected after add(), instead of retaining all exports at once.
self.onmessage = async (event: MessageEvent<{ project: Project; includeProject: boolean; allowPartial: boolean; compare?: CheckSource }>) => {
  try {
    const { project, includeProject, compare } = event.data;
    const { result } = project;
    const folder = Array.isArray(compare);
    const archive = compare ? new CheckArchive(folder ? compare : new Uint8Array(await compare.arrayBuffer())) : new ZipBuilder();
    if (includeProject) {
      await archive.add('project.json', JSON.stringify(project, null, 1));
      if (result) await archive.add('layout.json', JSON.stringify(result.layout, null, 1));
    }
    const nested = cuttingFiles(project);
    const checks = folder ? undefined : drawingChecks(project);
    if (project.order || checks?.size) {
      const review = reviewOrder(designsFor(projectBoards(project)), project.order);
      if (project.order && checks) await archive.add('order-check.csv', countsCsv(project.name, review, checks));
      if (project.order && (review.issues.length || (review.unplaced && !event.data.allowPartial))) {
        if (!includeProject) throw new Error('Check the order before downloading cutting files.');
        // A project in progress is always portable, including while a drawing is missing.
        self.postMessage({ type: 'done', value: archive.finish() });
        return;
      }
      if (checks) {
        const list = cuttingList(nested, review);
        if (list.length && checks.size) await archive.add('CHECK-BEFORE-CUTTING.txt', drawingNote(checks, list));
        if (list.length && project.order) await archive.add('cutting-list.csv', cuttingCsv(project.name, list, review.unplaced > 0, checks));
      }
    }
    if (!nested.length && !includeProject) throw new Error('No completed layout to export.');
    if (nested.length) await init();
    let files = 0;
    for (const { library, request, result, sheets, label } of nested) {
      const lib = JSON.stringify(library), req = JSON.stringify(forFiles(request, project)), layout = JSON.stringify(result.layout);
      for (const sheet of sheets) for (const { format, name } of sheet.files) {
        if (folder && format !== 'dxf') continue;
        let file: string;
        try {
          file = export_sheet(lib, req, layout, sheet.id, format, format === 'lbrn2' ? (project.lightburnOutline ?? true) : !!project.sheetMarks);
        } catch (error) { throw label ? new Error(`board ${label}: ${String(error).replace(/^Error: /, '')}`) : error; }
        await archive.add(folder ? name : `sheets/${name}`, file);
        files++;
      }
    }
    if (!files && !includeProject) throw new Error('Every sheet is marked as already cut, so there is nothing to download.');
    self.postMessage({ type: 'done', value: archive.finish() });
  } catch (error) {
    self.postMessage({ type: 'error', message: String(error) });
  }
};
