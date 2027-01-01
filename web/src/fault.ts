// The app says what is wrong with a job in plain Errors. These kinds mean that the program itself failed, or ran out of memory.
const kinds = ['TypeError', 'RangeError', 'ReferenceError', 'RuntimeError'];

/** An error as a worker can send it: copied whole, the engine's RuntimeError would arrive as a plain Error. */
export type Fault = Pick<Error, 'name' | 'message' | 'stack'>;
export const faultIn = (e: unknown): Fault | undefined =>
  (e instanceof Error && kinds.includes(e.name) ? { name: e.name, message: e.message, stack: e.stack } : undefined);
/** A worker or an engine whose file did not load, for example in a page left open while a new version was published. */
export const unloaded = (e = new Error()): Fault => ({ name: 'LoadError', message: e.message, stack: e.stack });

/** Load the engine, once more after a second when its download broke off. */
export const loadAgain = (load: () => Promise<unknown>) =>
  load().catch(() => new Promise((wait) => setTimeout(wait, 1000)).then(load));

/** Report a fault that was caught as if nobody had: the browser logs it, and the hosted page reports its kind and
 *  place, never its message (docs/PRIVACY.md). */
export function reportFault(fault: Fault | undefined) {
  if (fault) globalThis.reportError?.(Object.assign(new Error(), fault));
}
