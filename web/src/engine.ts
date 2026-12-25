import type { CheckReport, DrawingFile, FileName, ImportSelection, Layout, Library, LibraryPart, ListText, NestRequest, NestResult, OffcutOptions, OffcutReport, PartLabels, PartName, PartsList, Pricing, Project, QuoteResult, Remnant, RequestPart, SheetImport } from './types';
import { jobSheetOf } from './job-sheet';
import type { Printed } from './job-sheet';
import type { ListReading } from './parts-list';
import { betterPartial, betterResult } from './scoring';
import { showsOutline } from './export-names';
import { inOrder } from './sheets';
import type { Unit } from './units';

type Progress = (t: number, material: number, layout?: Layout) => void;
type Pending = { resolve: (v: string) => void; reject: (e: Error) => void; progress?: Progress };

/** What happened to an engine that answers no more. */
type Broken = { broken: 'did not load' | 'stopped'; message?: string };
/** Whether this page comes from the downloaded program, `nestbolt app`, and not from the website: see crates/cli/src/pack.rs. */
const fromProgram = 'program' in document.documentElement.dataset;
/** A file of the engine is missing for good once the website was updated under an open page: only a reload helps then. */
const engineError = ({ broken, message }: Broken) => new Error(`The nesting engine ${broken}${message ? ` (${message})` : ''}. `
  + (broken === 'stopped' ? 'Try again.' : `${fromProgram ? 'Start Nestbolt again if its window is closed' : 'Check your connection'}`
    + ' and try again, or save the project and reload the page.'));

/** A Web Worker running the WebAssembly engine, addressed by request ids. */
class EngineWorker {
  private worker = new Worker(new URL('./worker.ts', import.meta.url), { type: 'module' });
  private pending = new Map<number, Pending>();
  private next = 0;
  /** It did not load, or it stopped: why no call will be answered any more. */
  broken: Broken | null = null;
  /** Linear memory of this worker's engine after its last finished request. */
  memory = 0;

  constructor() {
    this.worker.onmessage = (event) => {
      const { id, type } = event.data;
      const p = this.pending.get(id);
      if (!p) return;
      if (type === 'progress') {
        p.progress?.(event.data.t, event.data.material, event.data.layout ? inOrder(JSON.parse(event.data.layout)) : undefined);
      }
      else {
        this.pending.delete(id);
        this.memory = event.data.memory ?? this.memory;
        if (type === 'done') p.resolve(event.data.value);
        else p.reject(event.data.broken ? engineError(event.data) : new Error(event.data.message));
        if (event.data.broken) this.fail(event.data);
      }
    };
    // Without a message, the worker's own script did not load.
    this.worker.onerror = ({ message }) => this.fail({ broken: message ? 'stopped' : 'did not load', message });
  }

  private fail(why: Broken) {
    this.broken = why;
    this.worker.terminate();
    for (const p of this.pending.values()) p.reject(engineError(why));
    this.pending.clear();
  }

  call(type: string, args: unknown, progress?: Progress): Promise<string> {
    // It can break after it was chosen for a call, while the file to hand over is still being read.
    if (this.broken) return Promise.reject(engineError(this.broken));
    const id = this.next++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject, progress });
      this.worker.postMessage({ id, type, args });
    });
  }

  terminate() {
    this.worker.terminate();
    for (const p of this.pending.values()) p.reject(new Error('cancelled'));
    this.pending.clear();
  }
}

let utility: EngineWorker | null = null;
/** The engine for everything but searches: the same one until it breaks, and then a new one. */
const tool = () => (utility && !utility.broken ? utility : (utility = new EngineWorker()));

/** Names for drawings added to a job that has `taken`, so that each file and part id means one of them. */
export async function nameFiles(names: string[], taken: { files?: string[]; ids?: string[] } = {}): Promise<(FileName & { stem: string })[]> {
  return JSON.parse(await tool().call('name_files', { names, taken }));
}

export async function importFiles(files: DrawingFile[], tolerance = 0, closeGapsMm?: number, selection: ImportSelection = {}): Promise<Library> {
  return JSON.parse(await tool().call('import', { files, tolerance, closeGapsMm, ...selection }));
}

export const mirroredId = (id: string) => `${id}-mirrored`;

/** The mirror image of a part, with its engraving, pockets and holes. */
export async function mirrorPart(part: LibraryPart): Promise<LibraryPart> {
  return JSON.parse(await tool().call('mirror_part', { part }));
}

export async function inspectFiles(files: { name: string; text: string }[]): Promise<NonNullable<Library['imports']>> {
  return JSON.parse(await tool().call('inspect', { files }));
}

export async function importSheet(file: { name: string; text: string }, closeGapsMm?: number, selection: ImportSelection = {}): Promise<SheetImport> {
  return JSON.parse(await tool().call('import_sheet', { file, closeGapsMm, ...selection }));
}

export async function readDrawingFile(file: File): Promise<{ name: string; text: string }> {
  const text = await tool().call('decode', { name: file.name, bytes: new Uint8Array(await file.arrayBuffer()) });
  return { name: file.name, text };
}

/** The text of a parts list's file, or of one sheet of a workbook. */
export async function decodeList(file: string, bytes: Uint8Array, sheet?: string): Promise<ListText> {
  return JSON.parse(await tool().call('decode_list', { name: file, bytes, sheet }));
}

/** What a parts list asks for beside these drawings. Their names and sizes are all that the engine needs of them. */
export async function readList(library: Library | null, { name, text, unit_mm }: PartsList): Promise<ListReading> {
  const { version = 1, tolerance = 0.005, sheet_outlines, lightburn, parts = [] } = library ?? {};
  const known = { version, tolerance, warnings: [], sheet_outlines, lightburn: lightburn && { ...lightburn, xml: '' },
    parts: parts.map(({ id, source, area_mm2, bounds_mm }) => (
      { id, source, area_mm2, bounds_mm, outer: { start: [0, 0], segments: [] }, holes: [], polygon: { outer: [], holes: [] } })) };
  const read = JSON.parse(await tool().call('add_list', { library: JSON.stringify(known), name, text, options: JSON.stringify({ unit_mm }) }));
  const { version: v, tolerance: t, warnings, parts: all } = read.library;
  return { report: read.report, library: { version: v, tolerance: t, warnings, parts: all.filter((p: LibraryPart) => p.source.startsWith(`${name}#`)) } };
}

export async function validate(library: Library, request: NestRequest, layout: unknown): Promise<CheckReport> {
  return JSON.parse(await tool().call('validate', {
    library: JSON.stringify(library), request: JSON.stringify(request), layout: JSON.stringify(layout) }));
}

export async function exportSheet(library: Library, request: NestRequest, layout: Layout, sheet: string,
  format: 'svg' | 'dxf' | 'lbrn2', outline = format === 'lbrn2' || showsOutline(request, layout, sheet)): Promise<string> {
  return tool().call('export', { library: JSON.stringify(library), request: JSON.stringify(request),
    layout: JSON.stringify(layout), sheet, format, outline });
}

export async function extractOffcuts(library: Library, request: NestRequest, layout: unknown,
  sheet = '', options: OffcutOptions = {}): Promise<OffcutReport> {
  return JSON.parse(await tool().call('extract_offcuts', {
    library: JSON.stringify(library), request: JSON.stringify(request),
    layout: JSON.stringify(layout), sheet, options: JSON.stringify(options) }));
}

export async function exportOffcut(remnant: Remnant, format: 'svg' | 'dxf'): Promise<string> {
  return tool().call('export_offcut', { remnant: JSON.stringify(remnant), format });
}

export async function quoteLayout(library: Library, request: NestRequest, layout: unknown,
  pricing: Pricing = {}): Promise<QuoteResult> {
  return JSON.parse(await tool().call('quote', {
    library: JSON.stringify(library), request: JSON.stringify(request),
    layout: JSON.stringify(layout), pricing: JSON.stringify(pricing) }));
}

/** The number and the name of each of these parts, in their order. Names need the size of the drawings, and not how they look. */
export async function partNames({ lightburn, warnings: _, ...library }: Library, parts: Pick<RequestPart, 'id' | 'name'>[]): Promise<PartName[]> {
  const known = { ...library, warnings: [], lightburn: lightburn && { ...lightburn, xml: '' }, parts: library.parts.map(({ id, source, name, area_mm2, bounds_mm }) => (
    { id, source, name, area_mm2, bounds_mm, outer: { start: [0, 0], segments: [] }, holes: [], polygon: { outer: [], holes: [] } })) };
  return JSON.parse(await tool().call('part_names', { library: JSON.stringify(known), request: JSON.stringify({ parts: parts.map(({ id, name }) => ({ id, name })), sheets: [] }) }));
}

/** The labels that the cut files get with `request.labels`; null without them, and for a LightBurn project. */
export async function partLabels(library: Library, request: NestRequest): Promise<PartLabels | null> {
  return JSON.parse(await tool().call('part_labels', { library: JSON.stringify(library), request: JSON.stringify(request) }));
}

/** The pages for the workshop, as a file of their own: every sheet with the number on each piece, and all parts in a table. */
export async function jobSheet(printed: Printed, unit: Unit): Promise<string> {
  const { request, layout, options } = jobSheetOf(printed, unit);
  return tool().call('job_sheet', { library: JSON.stringify(printed.library), request: JSON.stringify(request), layout: JSON.stringify(layout), options: JSON.stringify(options) });
}

/** Benchmark run of a polygon job in its own worker, the same search as `nestbolt sheets`. */
export async function nestJob(job: string, seconds: number, seed: number, repeatable = false) {
  const worker = new EngineWorker();
  try {
    const value = await worker.call('nest_job', { job, seconds, seed, repeatable });
    return { result: JSON.parse(value), memoryBytes: worker.memory };
  } finally {
    worker.terminate();
  }
}

/** Not every part has a place. `result` is the best layout found, with what it lacks and why in `result.missing`. */
export class PartsMissing extends Error {
  constructor(readonly result: NestResult) {
    super(result.missing!.message);
  }
}

/** Run independent searches (seeds seed, seed+1, ...) and keep the best valid one. Without a valid one the best layout that
 * lacks parts comes with a `PartsMissing` error, or is the result when the request allows missing parts. */
export class Portfolio {
  private workers: EngineWorker[] = [];

  async run(library: Library, request: NestRequest,
    options: { seconds: number; seed: number; workers: number; repeatable: boolean; live?: number },
    onProgress: (worker: number, t: number, material: number, layout?: Layout) => void): Promise<NestResult> {
    this.workers = Array.from({ length: Math.max(1, options.workers) }, () => new EngineWorker());
    const lib = JSON.stringify(library);
    const req = JSON.stringify(request);
    const runs = this.workers.map((w, i) =>
      w.call('nest', { library: lib, request: req, seconds: options.seconds, seed: options.seed + i, repeatable: options.repeatable,
        live: options.live ?? 0,
        // One worker spends a moment on a layout to look at; the others search from the start.
        firstLook: i === 0 && !!options.live }, (t, m, layout) => onProgress(i, t, m, layout)).then((v) => { const found = JSON.parse(v) as NestResult; return { ...found, layout: inOrder(found.layout) }; }));
    const settled = await Promise.allSettled(runs);
    this.stop();
    const found = settled.flatMap((s) => (s.status === 'fulfilled' ? [s.value] : []));
    const ok = found.filter((r) => r.validation.valid);
    const partial = found.filter((r) => r.missing);
    if (!ok.length && partial.length) {
      const most = partial.reduce((a, b) => betterPartial(b, a) ? b : a);
      if (request.allow_missing && most.layout.placements.length) return most;
      throw new PartsMissing(most);
    }
    if (!ok.length) {
      const failure = settled.find((s) => s.status === 'rejected') as PromiseRejectedResult | undefined;
      throw failure?.reason ?? new Error('no valid layout');
    }
    return ok.reduce((a, b) => betterResult(b, a, request.mode) ? b : a);
  }

  stop() {
    for (const w of this.workers) w.terminate();
    this.workers = [];
  }
}

/** One short-lived worker owns export text/ZIP buffers and releases its engine
 * after returning the finished Blob. No large strings/buffers cross the UI. */
export function exportArchive(project: Project, includeProject: boolean, unit: Unit = 'mm'): Promise<Blob> {
  const worker = new Worker(new URL('./archive-worker.ts', import.meta.url), { type: 'module' });
  return new Promise<Blob>((resolve, reject) => {
    worker.onmessage = event => {
      if (event.data.type === 'done' && event.data.value instanceof Blob) resolve(event.data.value);
      else reject(new Error(event.data.message || 'archive worker returned no download'));
    };
    worker.onerror = event => reject(new Error(event.message || 'archive worker failed'));
    worker.onmessageerror = () => reject(new Error('archive worker could not return the download'));
    worker.postMessage({ project, includeProject, unit });
  }).finally(() => worker.terminate());
}

export { exportFilename } from './export-names';
