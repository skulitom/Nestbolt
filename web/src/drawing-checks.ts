import { outdated } from './boards.js';
import { placeText } from './import-failures.js';
import { drawingName } from './part-source.js';
import type { ImportEntry, ImportSource, Project } from './types.js';

/** A quantity check counts only the parts that made it into the job. Keep
 * omissions alongside the files that go to a second person or computer. */
export type DrawingChecks = ReadonlyMap<string, readonly string[]>;

// Keep names on one line in the text note and limit what is repeated on
// every affected row of a large job.
function label(value: string) {
  const text = value.replace(/[\r\n\t]+/g, ' ');
  return text.length > 120 ? text.slice(0, 119) + '…' : text;
}
const source = ({ entity, layer, id }: ImportSource) =>
  `${label(id || entity)}${layer ? ` on layer ${label(layer)}` : ''}`;

// Use the structured report, not warning text. A layer deliberately switched
// off, an annotation, a successful repair or a missing colour is not a failed cut.
function omission(file: string, e: ImportEntry): string | undefined {
  switch (e.kind) {
    case 'degenerate_contour':
      return `Check for missing cutouts. Skipped a contour with no area (${source(e.source)}).`;
    case 'outline_crosses':
      return `A part was skipped because its outline crosses or touches itself (${source(e.source)}${e.at_mm ? `, near ${placeText(file, e.at_mm, 'mm')}` : ''}).`;
    case 'unknown_block':
      return `Missing block “${label(e.block)}” (${source(e.source)}). Its shapes were skipped.`;
    case 'unresolved_use':
      // External references can contain paths or whole data URLs.
      return `Missing SVG reference${e.href.startsWith('#') ? ` ${label(e.href)}` : ''} (${source(e.source)}).`;
    case 'skipped':
      if (e.reason === 'invalid_spline' || e.reason === 'rational_spline')
        return `A spline could not be read (${source(e.source)}).`;
      if (e.reason === 'unsupported') return `Unsupported shape skipped (${source(e.source)}).`;
  }
}

type Job = Pick<Project, 'library' | 'request' | 'board' | 'boards' | 'failed' | 'unopened'>;

export function drawingChecks(job: Job): DrawingChecks {
  const jobs = [{ ...job, label: job.board }, ...job.boards ?? []];
  const listed = new Set<string>();
  const messages = new Map<string, Set<string>>();
  function add(file: string, reason: string) {
    if (!messages.has(file)) messages.set(file, new Set());
    messages.get(file)!.add(reason);
  }
  for (const { library, request, failed, label } of jobs) {
    const ids = new Set(request.parts.map(p => p.id));
    for (const part of library?.parts ?? []) if (ids.has(part.id)) listed.add(drawingName(part, library));
    const missing = new Set(failed?.asked.map(p => p.id));
    for (const part of failed?.parts ?? []) if (missing.has(part.id))
      add(drawingName(part), `The drawing could not be read. Its parts are missing${label ? ` from board ${label}` : ''}.`);
  }
  // Splitting a job copies the import report to every board. Report a problem
  // once, even if the board in view contains none of this drawing's parts.
  for (const { library, label } of jobs) for (const { file, report, newer, options } of library?.imports ?? []) {
    if (!listed.has(file)) continue;
    // Only a layer that someone unticked is left out on purpose. Without an outline of its own, or beside a layer
    // called CUT, its box never was ticked, and the shapes of a missing block can be on any layer. One that is engraved
    // or a sheet outline instead is in use, so what is missing on it still matters.
    const cut = options?.layers?.map(l => l.toLowerCase());
    const used = [cut, options?.engraveLayers, options?.sheetLayers].flatMap(all => all?.map(l => l.toLowerCase()) ?? []);
    const off = new Set(cut && options?.unticked?.map(l => l.toLowerCase()).filter(l => !used.includes(l)));
    for (const e of report.entries ?? []) {
      if ('source' in e && ((newer && e.source.layer !== label) || off.has(e.source.layer.toLowerCase()))) continue;
      const reason = omission(file, e);
      if (reason) add(file, reason);
    }
  }
  for (const change of outdated(jobs.map(b => b.library)))
    add(change.file, `Board ${change.board} differs from the latest drawing. Check the revision.`);
  for (const file of job.unopened ?? []) if (!messages.has(file))
    add(file, 'The drawing could not be opened. Check whether its parts are needed.');
  // Stable order when the same ZIP is downloaded from a different board.
  return new Map([...messages.keys()].sort().map(file => [file, [...messages.get(file)!].sort()]));
}

export const drawingAdvice = 'Compare the cutting files with the originals. Correct any missing cuts and reopen the drawings before cutting.';
