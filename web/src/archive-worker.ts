import init, { SheetExport } from './pkg/nestbolt_wasm.js';
import { forFiles } from './curves';
import { countsCsv, cuttingCsv, cuttingFiles, cuttingList, drawingNote } from './cutting-list';
import { drawingChecks } from './drawing-checks';
import { faultIn, loadAgain, unloaded, type Fault } from './fault';
import type { Project } from './types';
import { ZipBuilder } from './zip';
import { CheckArchive, type CheckSource } from './check-archive';
import { designsFor, projectBoards, reviewOrder } from './order';

// Regenerate the same cutting files for downloads and comparisons. Each text
// export can be collected after add(), instead of retaining all exports at once.
self.onmessage = async (event: MessageEvent<{ project: Project; includeProject: boolean; allowPartial: boolean; compare?: CheckSource }>) => {
  let fault: Fault | undefined;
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
    const total = nested.reduce((sum, board) => sum + board.sheets.length, 0);
    let done = 0, nextUpdate = 0;
    const progress = () => {
      // A sheet counts only once all of its requested files have been processed.
      const now = performance.now();
      if (total && (done === total || now >= nextUpdate)) {
        self.postMessage({ type: 'progress', done, total });
        nextUpdate = now + 150;
      }
    };
    progress();
    if (nested.length) await loadAgain(() => init()).catch((error) => { fault = unloaded(error); throw error; });
    let files = 0;
    const names = new Set<string>();
    for (const { library, request, result, sheets, label } of nested) {
      if (!sheets.length) continue;
      // A handle belongs to this board in this export only. Check all its
      // placements together and release the WASM data before the next board.
      let checked: SheetExport | undefined;
      try {
        checked = new SheetExport(JSON.stringify(library), JSON.stringify(forFiles(library, request, project)), JSON.stringify(result.layout));
        for (const sheet of sheets) {
          for (const { format, name } of sheet.files) {
            if (folder && format !== 'dxf') continue;
            // Who unpacks the ZIP would keep one of the two, without a word. Only ids from elsewhere, such as a:1 and a*1, get that far.
            const isTaken = names.has(name);
            if (isTaken && !includeProject) throw new Error(`Two sheets would be saved as ${name}. Give them other ids, without signs that a file name cannot have.`);
            // A project in progress is always portable.
            const own = isTaken ? `${done + 1}-${name}` : name;
            names.add(own);
            const outline = format === 'lbrn2' ? (project.lightburnOutline ?? true) : !!project.sheetMarks;
            const file = checked.sheet(sheet.id, format, outline);
            await archive.add(folder ? own : `sheets/${own}`, file);
            files++;
          }
          done++;
          progress();
        }
      } catch (error) {
        throw label ? new Error(`board ${label}: ${String(error).replace(/^Error: /, '')}`, { cause: error }) : error;
      } finally {
        checked?.free();
      }
    }
    if (!files && !includeProject) throw new Error('Every sheet is marked as already cut, so there is nothing to download.');
    self.postMessage({ type: 'done', value: archive.finish() });
  } catch (error) {
    self.postMessage({ type: 'error', message: String(error), fault: fault ?? faultIn((error as Error)?.cause ?? error) });
  }
};
