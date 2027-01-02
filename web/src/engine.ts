import type { CheckReport, ImportSelection, Layout, Library, LibraryPart, NestRequest, NestResult, OffcutOptions, OffcutReport, Pricing, Project, QuoteResult, Remnant, SheetImport } from './types';
import { bestCheckedResult } from './scoring';
import type { ArchiveReport, CheckSource } from './check-archive';
import { reportFault, unloaded } from './fault';

type Progress = (t: number, material: number, layout?: Layout, stage?: string) => void;
/** Said where a file of the app could not be downloaded. */
const NOT_LOADED = 'The engine did not load. Check the connection and try again. If it still does not load, save your work and reload this page.';
const notLoaded = (message: string) => (/^(Range|Reference)Error/.test(message) ? message : NOT_LOADED); // No memory for it, or no WebAssembly.
type Pending = { resolve: (v: string) => void; reject: (e: Error) => void; progress?: Progress };

/** A Web Worker running the WebAssembly engine, addressed by request ids. */
class EngineWorker {
  private worker = new Worker(new URL('./worker.ts', import.meta.url), { type: 'module' });
  private pending = new Map<number, Pending>();
  private next = 0;
  /** Linear memory of this worker's engine after its last finished request. */
  memory = 0;

  constructor() {
    this.worker.onmessage = (event) => {
      const { id, type } = event.data;
      const p = this.pending.get(id);
      if (!p) return;
      if (type === 'progress') {
        p.progress?.(event.data.t, event.data.material, event.data.layout ? JSON.parse(event.data.layout) : undefined, event.data.stage);
      }
      else {
        this.pending.delete(id);
        this.memory = event.data.memory ?? this.memory;
        if (type === 'done') p.resolve(event.data.value);
        else {
          reportFault(event.data.fault);
          const unusable = event.data.fault?.name === 'LoadError', message = unusable ? notLoaded(event.data.message) : event.data.message;
          p.reject(new Error(message));
          // A worker without its engine fails every request. The next one gets a worker that loads it anew.
          if (unusable) {
            if (utility === this) down = { until: performance.now() + 300, message };
            this.terminate(message);
          }
        }
      }
    };
    this.worker.onerror = (event) => {
      if (!event.message) reportFault(unloaded());
      this.terminate(event.message || NOT_LOADED);
    };
    this.worker.onmessageerror = () => this.terminate('The engine could not return its result.');
  }

  call(type: string, args: unknown, progress?: Progress): Promise<string> {
    const id = this.next++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject, progress });
      try { this.worker.postMessage({ id, type, args }); }
      catch (e) { this.pending.delete(id); reject(e); }
    });
  }

  terminate(reason = 'cancelled') {
    // An interrupted check must be able to retry on a fresh engine.
    if (utility === this) utility = null;
    this.worker.terminate();
    for (const p of this.pending.values()) p.reject(new Error(reason));
    this.pending.clear();
  }
}

let utility: EngineWorker | null = null;
/** An engine that just failed to load is not asked for again at once: the other files of an import would each wait for it. */
let down = { until: 0, message: '' };
function tool() {
  if (performance.now() < down.until) throw new Error(down.message);
  return (utility ??= new EngineWorker());
}

export async function importFiles(files: { name: string; text: string }[], tolerance = 0, closeGapsMm?: number, selection: ImportSelection = {}): Promise<Library> {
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
  const bytes = new Uint8Array(await file.arrayBuffer()); // First: a worker that is gone by then would never answer.
  const text = await tool().call('decode', { name: file.name, bytes });
  return { name: file.name, text };
}

export async function validate(library: Library, request: NestRequest, layout: unknown): Promise<CheckReport> {
  return JSON.parse(await tool().call('validate', {
    library: JSON.stringify(library), request: JSON.stringify(request), layout: JSON.stringify(layout) }));
}

export async function exportSheet(library: Library, request: NestRequest, layout: unknown, sheet: string,
  format: 'svg' | 'dxf' | 'lbrn2', outline = format === 'lbrn2'): Promise<string> {
  return tool().call('export', { library: JSON.stringify(library), request: JSON.stringify(request),
    layout: JSON.stringify(layout), sheet, format, outline });
}

export async function extractOffcuts(library: Library, request: NestRequest, layout: unknown,
  sheet = '', options: OffcutOptions = {}): Promise<OffcutReport> {
  return JSON.parse(await tool().call('extract_offcuts', {
    library: JSON.stringify(library), request: JSON.stringify(request),
    layout: JSON.stringify(layout), sheet, options: JSON.stringify(options) }));
}

export async function exportOffcut(remnant: Remnant, format: 'svg' | 'dxf' | 'dxf_inches'): Promise<string> {
  return tool().call('export_offcut', { remnant: JSON.stringify(remnant), format });
}

export async function quoteLayout(library: Library, request: NestRequest, layout: unknown,
  pricing: Pricing = {}, since?: { request: NestRequest; layout: Layout; pricing: Pricing }): Promise<QuoteResult> {
  return JSON.parse(await tool().call('quote', {
    library: JSON.stringify(library), request: JSON.stringify(request),
    layout: JSON.stringify(layout), pricing: JSON.stringify(pricing),
    ...(since ? { since: JSON.stringify(since) } : {}) }));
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

/** Run independent searches (seeds seed, seed+1, ...) and keep the best valid one. */
export class Portfolio {
  private workers: EngineWorker[] = [];

  async run(library: Library, request: NestRequest,
    options: { seconds: number; seed: number; workers: number; repeatable: boolean; timeLimitSeconds?: number; live?: number },
    onProgress: (worker: number, t: number, material: number, layout?: Layout) => void,
    /** Every search is over, and at least one worker still checks the leads of its layout. */
    onLeads: () => void): Promise<NestResult> {
    this.workers = Array.from({ length: Math.max(1, options.workers) }, () => new EngineWorker());
    const lib = JSON.stringify(library);
    const req = JSON.stringify(request);
    const searching = new Set(this.workers.keys()), checking = new Set<number>();
    const over = (i: number) => { if (searching.delete(i) && !searching.size && checking.size) onLeads(); };
    const runs = this.workers.map((w, i) =>
      w.call('nest', { library: lib, request: req, seconds: options.seconds, seed: options.seed + i, repeatable: options.repeatable,
        live: options.live ?? 0, timeLimitSeconds: options.timeLimitSeconds,
        // One worker spends a moment on a layout to look at; the others search from the start.
        firstLook: i === 0 && !!options.live }, (t, m, layout, stage) => {
        if (stage !== 'leads') return onProgress(i, t, m, layout);
        checking.add(i);
        over(i);
      }).then((v) => JSON.parse(v) as NestResult).finally(() => { checking.delete(i); over(i); }));
    const settled = await Promise.allSettled(runs);
    this.stop();
    return bestCheckedResult(settled, request.mode);
  }

  stop() {
    for (const w of this.workers) w.terminate();
    this.workers = [];
  }
}

export interface SheetProgress { done: number; total: number }
interface ArchiveActivity { signal: AbortSignal; progress: (step: SheetProgress) => void }

/** One short-lived worker owns all the export text and ZIP buffers. The UI
 * receives either a Blob to download or the result of checking a local file. */
function archiveWorker<T extends Blob | ArchiveReport>(request: { project: Project; includeProject: boolean; allowPartial: boolean; compare?: CheckSource },
  accepts: (value: Blob | ArchiveReport) => value is T, { signal, progress }: ArchiveActivity): Promise<T> {
  const worker = new Worker(new URL('./archive-worker.ts', import.meta.url), { type: 'module' });
  let abort: () => void;
  return new Promise<T>((resolve, reject) => {
    abort = () => reject(new DOMException('Cancelled', 'AbortError'));
    if (signal.aborted) return abort();
    signal.addEventListener('abort', abort, { once: true });
    worker.onmessage = event => {
      if (signal.aborted) return;
      if (event.data.type === 'progress') {
        const { done, total } = event.data;
        progress({ done, total });
        return;
      }
      if (event.data.type === 'done' && accepts(event.data.value)) resolve(event.data.value);
      else {
        reportFault(event.data.fault);
        reject(new Error(event.data.fault?.name === 'LoadError' ? notLoaded(event.data.message)
          : event.data.message?.replace(/^Error: /, '') || 'The archive worker returned no result.'));
      }
    };
    worker.onerror = event => {
      if (!event.message) reportFault(unloaded());
      reject(new Error(event.message || NOT_LOADED));
    };
    worker.onmessageerror = () => reject(new Error('The archive worker could not return its result.'));
    worker.postMessage(request);
  }).finally(() => {
    signal.removeEventListener('abort', abort);
    worker.terminate();
  });
}

export function exportArchive(project: Project, includeProject: boolean, allowPartial: boolean, activity: ArchiveActivity): Promise<Blob> {
  return archiveWorker({ project, includeProject, allowPartial }, (v): v is Blob => v instanceof Blob, activity);
}

export function checkArchive(project: Project, compare: CheckSource, allowPartial: boolean, activity: ArchiveActivity): Promise<ArchiveReport> {
  return archiveWorker({ project, includeProject: false, allowPartial, compare }, (v): v is ArchiveReport =>
    !(v instanceof Blob) && Number.isSafeInteger(v?.matched) && v.matched >= 0
      && [v.missing, v.changed, v.extra].every(Array.isArray), activity);
}

export { exportFilename } from './export-names';
