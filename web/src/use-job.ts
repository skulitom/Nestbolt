import { useEffect, useRef, useState } from 'preact/hooks';
import { begin, close, file, learn, record, redo, settle, undo } from './history';
import type { History } from './history';
import type { Job } from './job';
import type { CheckReport, Layout } from './types';
import { isBrowsers, notTyped, typedIn, watchTyping } from './typing';

/** The job on screen with its history. */
export function useJob(first: () => Job) {
  const [history, show] = useState(() => begin(first()));
  // Changes that follow each other before the app is drawn again, and work that ends later, build on the newest job.
  const latest = useRef(history);
  const put = (next: History) => { latest.current = next; show(next); };
  useEffect(watchTyping, []);
  return {
    job: history.present,
    now: () => latest.current.present,
    /** One step, or a part of the last one when that has the same `by` (see `record`). */
    change: (to: (job: Job) => Job, by?: object) => put(record(latest.current, to(latest.current.present), by ?? typedIn())),
    close: () => put(close(latest.current)),
    settle: (layout: Layout, report: CheckReport) => put(settle(latest.current, layout, report)),
    learn: (told: (job: Job) => Job) => put(learn(latest.current, told)),
    file: (asked: Job, nested: (job: Job) => Job) => put(file(latest.current, asked, nested)),
    canUndo: history.past.length > 0,
    canRedo: history.future.length > 0,
    /** One step back, or forward again; the job there was before, or null when there is no further step. */
    go: (back: boolean): Job | null => {
      const from = latest.current;
      const to = (back ? undo : redo)(from);
      if (!to) return null;
      put(to);
      notTyped();
      return from.present;
    },
  };
}

const MAC = /Mac|iP(hone|ad|od)/.test(navigator.platform);
export const UNDO_KEYS = MAC ? '⌘Z' : 'Ctrl+Z';
export const REDO_KEYS = MAC ? '⇧⌘Z' : 'Ctrl+Y';
export const PRINT_KEYS = MAC ? '⌘P' : 'Ctrl+P';

/** Ctrl+Z, and Ctrl+Shift+Z or Ctrl+Y, anywhere on the page but in a box with typed text. */
export function useUndoKeys(go: (back: boolean) => void) {
  const latest = useRef(go);
  latest.current = go;
  useEffect(() => {
    const press = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.altKey || !(event.ctrlKey || event.metaKey)) return;
      // On a keyboard without Latin letters the key's place counts.
      const key = /^[a-z]$/i.test(event.key) ? event.key.toLowerCase() : event.code === 'KeyZ' ? 'z' : event.code === 'KeyY' ? 'y' : '';
      const back = key === 'z' && !event.shiftKey;
      if (!(back || key === 'z' || (key === 'y' && !event.shiftKey)) || isBrowsers(event.target, back)) return;
      event.preventDefault();
      // Behind an open window, such as the one for parts lists, nobody would see what changes.
      if (!document.querySelector('dialog[open]')) latest.current(back);
    };
    document.addEventListener('keydown', press);
    return () => document.removeEventListener('keydown', press);
  }, []);
}
