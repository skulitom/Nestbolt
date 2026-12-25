import type { Polygon, RequestSheet } from './types.js';

// The shelf: leftovers that wait for a job, kept in this browser (IndexedDB) and in no project, as every job can take
// them. They stay in a database of their own, so that a project and the shelf cannot harm each other.

export interface Leftover {
  id: string;
  /** The sheet as a job takes it: its name, its shape with the bad spots, its margins, how many there are. */
  sheet: RequestSheet;
  /** Where it is from: a drawing, or the job that left it. */
  from?: string;
  /** When it was put here. */
  date: string;
  /** How many are cut already, by the jobs that took it. */
  taken?: Record<string, number>;
  /** When that last changed. */
  noted?: string;
  /** It is what such a job left of another one, and goes if that one was not cut after all. */
  after?: string;
}

/** How many of a leftover are still there. */
export const stillThere = ({ sheet, taken = {} }: Leftover) => Math.max(0, (sheet.count ?? 1) - Object.values(taken).reduce((n, k) => n + k, 0));

const [DB, STORE] = ['nestbolt-leftovers', 'leftovers'];
/** One stays for so long after it was used up, as somebody may take the cut mark back. */
const USED_UP_DAYS = 30;

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(DB, 1);
    request.onupgradeneeded = () => request.result.createObjectStore(STORE, { keyPath: 'id' });
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

async function run(mode: IDBTransactionMode, body: (store: IDBObjectStore) => void): Promise<void> {
  const db = await open();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE, mode);
    body(tx.objectStore(STORE));
    tx.oncomplete = () => { db.close(); resolve(); };
    tx.onabort = () => { db.close(); reject(tx.error ?? new Error('the browser stopped saving')); };
  });
}

// Another tab can take a leftover too.
const others = typeof BroadcastChannel === 'undefined' ? null : new BroadcastChannel('nestbolt.leftovers');
export function watchShelf(back: () => void) {
  if (others) others.onmessage = back;
  return () => { if (others) others.onmessage = null; };
}

/** All of them, the newest first, with those that are used up. */
export async function readShelf(): Promise<Leftover[]> {
  let all: Leftover[] = [];
  await run('readonly', (store) => { const every = store.getAll(); every.onsuccess = () => { all = every.result; }; });
  const old = new Date(Date.now() - USED_UP_DAYS * 86_400_000).toISOString();
  const over = all.filter((l) => !stillThere(l) && (l.noted ?? l.date) < old);
  if (over.length) await run('readwrite', (store) => { for (const { id } of over) store.delete(id); });
  return all.filter((l) => !over.includes(l)).sort((a, b) => b.date.localeCompare(a.date));
}

export async function putOnShelf(leftovers: Leftover[]) {
  await run('readwrite', (store) => { for (const l of leftovers) store.put(l); });
  others?.postMessage(null);
}

export async function takeOffShelf(id: string) {
  await run('readwrite', (store) => { store.delete(id); });
  others?.postMessage(null);
}

/** How many of a leftover are cut in the job that took it. When there are fewer than before, what was kept of them goes. */
export async function noteTaken(id: string, take: string, n: number) {
  await run('readwrite', (store) => {
    // Another tab may have changed the others meanwhile, so they are read again.
    const every: IDBRequest<Leftover[]> = store.getAll();
    every.onsuccess = () => {
      const one = every.result.find((l) => l.id === id);
      if (!one) return;
      const { [take]: before = 0, ...taken } = one.taken ?? {};
      store.put({ ...one, taken: n ? { ...taken, [take]: n } : taken, noted: new Date().toISOString() });
      if (n < before) for (const l of every.result) if (l.after === take && !Object.keys(l.taken ?? {}).length) store.delete(l.id);
    };
  });
  others?.postMessage(null);
}

// ---- The shelf as a file, for another computer ----

export const shelfFile = (leftovers: Leftover[]) => JSON.stringify({ nestbolt_leftovers: 1, leftovers }, null, 1);

const number = (v: unknown, least = 0): v is number => typeof v === 'number' && Number.isFinite(v) && v >= least;
const ring = (v: unknown) => Array.isArray(v) && v.length > 2 && v.every((p) => Array.isArray(p) && p.length === 2 && p.every((x) => number(x, -Infinity)));
const shape = (v: unknown) => Array.isArray(v) && (v as Polygon[]).every((p) => ring(p?.outer) && Array.isArray(p.holes) && p.holes.every(ring));

/** A leftover of such a file, with nothing in it that is not one's own, or null. */
function leftoverFrom(value: unknown): Leftover | null {
  const { id, date, from, taken, after, sheet } = (value ?? {}) as Leftover;
  const { name, width_mm, height_mm, margins_mm, outline_mm = [], defects_mm = [], outline_tolerance_mm = 0, count, use_first } = (sheet ?? {}) as RequestSheet;
  const { left, right, bottom, top } = margins_mm ?? {};
  const sound = typeof id === 'string' && !!id && typeof date === 'string' && !Number.isNaN(Date.parse(date))
    && number(width_mm, 1e-3) && number(height_mm, 1e-3) && [left, right, bottom, top, outline_tolerance_mm].every((v) => number(v))
    && shape(outline_mm) && shape(defects_mm) && (count == null || (number(count, 1) && Number.isInteger(count)));
  if (!sound) return null;
  const cut = Object.entries(taken ?? {}).filter(([, n]) => number(n, 1));
  return { id, date: new Date(date).toISOString(), ...(typeof from === 'string' && from ? { from } : {}), ...(typeof after === 'string' && after ? { after } : {}), ...(cut.length ? { taken: Object.fromEntries(cut) } : {}),
    sheet: { ...(typeof name === 'string' ? { name } : {}), width_mm, height_mm, margins_mm: { left, right, bottom, top }, outline_mm, defects_mm, outline_tolerance_mm,
      count: count ?? 1, ...(use_first ? { use_first: true } : {}) } };
}

/** The leftovers of a file, and how many entries of it are none. */
export function leftoversIn(text: string): { leftovers: Leftover[]; unread: number } {
  let read: unknown;
  try { read = JSON.parse(text); } catch { read = null; }
  const all = (read as { nestbolt_leftovers?: unknown; leftovers?: unknown } | null)?.nestbolt_leftovers ? (read as { leftovers?: unknown }).leftovers : null;
  if (!Array.isArray(all)) throw new Error('This is no file of leftovers. Such a file comes from “Save to a file” on another computer’s shelf.');
  const leftovers = all.flatMap((v) => leftoverFrom(v) ?? []);
  return { leftovers, unread: all.length - leftovers.length };
}

/** The shelf with those of a file: they take the place of the ones that are here already, but what was cut stays cut. */
export const together = (here: Leftover[], file: Leftover[]): Leftover[] => file.map((l) => {
  const taken = { ...l.taken };
  const { taken: cut = {}, noted } = here.find((h) => h.id === l.id) ?? {};
  for (const [take, n] of Object.entries(cut)) taken[take] = Math.max(n, taken[take] ?? 0);
  return { ...l, ...(Object.keys(taken).length ? { taken } : {}), ...(noted ? { noted } : {}) };
});
