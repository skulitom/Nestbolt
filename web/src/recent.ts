// The projects that nobody saved: the one of each open tab, and the last ones. They have a database of their own, so that
// an older copy of the app in another tab goes on working with the saved projects (storage.ts).
import { boardOf, drawingsFit, emptyJob, newId } from './job';
import type { Job } from './job';
import type { Recent } from './project-state';
import type { PartsList } from './types';

const DB = 'nestbolt-recent';
/** `about` is all that a list of the projects needs, and `drawings` is what is large and seldom changes. The first two have
 * the project's id as their key. That of the drawings is new whenever they are, and `work` names it: where two tabs have the
 * same project, neither gets the drawings of the other. */
const STORES = ['about', 'work', 'drawings'] as const;
const newKey = (id: string) => `${id} ${newId()}`;
const drawingsOf = (id: string) => IDBKeyRange.bound(`${id} `, `${id} \uffff`);
/** The drawings: in `work` there is only a number for each, its place among them. */
const LARGE = ['files', 'library', 'inventory'] as const;

/** A project as it was kept: all of the job, and the lists that were typed and not used. */
export interface Kept { recent: Recent; job: Job; typed: PartsList[] }

let db: IDBDatabase | null = null;
function open(): Promise<IDBDatabase> {
  if (db) return Promise.resolve(db);
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(DB, 1);
    request.onupgradeneeded = () => { for (const store of STORES) request.result.createObjectStore(store); };
    request.onsuccess = () => {
      const forget = () => { db = null; written = null; };
      db = request.result;
      // The person cleared what the browser keeps, or a later copy of the app wants another form of it.
      db.onclose = forget;
      db.onversionchange = () => { db?.close(); forget(); };
      resolve(db);
    };
    request.onerror = () => reject(request.error);
  });
}

function write(db: IDBDatabase, body: (tx: IDBTransaction) => void): Promise<void> {
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORES, 'readwrite');
    tx.oncomplete = () => resolve();
    // A full disk can abort it after every request has succeeded.
    tx.onabort = () => reject(tx.error ?? new Error('the browser stopped saving'));
    try { body(tx); } catch (e) { tx.abort(); reject(e); return; }
    // When the page closes nobody comes back to end the transaction.
    tx.commit?.();
  });
}

const get = (tx: IDBTransaction, store: (typeof STORES)[number], key: string, how: 'get' | 'getKey' = 'get') => new Promise<any>((resolve, reject) => {
  const request = tx.objectStore(store)[how](key);
  request.onsuccess = () => resolve(request.result);
  request.onerror = () => reject(request.error);
});

type Large = Partial<Record<(typeof LARGE)[number], unknown>>;
/** What is written of a project, for each store. */
interface Records { about: Recent; work: { job: Large & { boards: Large[] }; typed: PartsList[]; drawings: string }; drawings?: unknown[] }

/** The drawings last written, and with which project: they are not written again while they are the same. */
interface Drawn {
  id: string;
  key: string;
  values: unknown[];
  /** There is room for them, as far as we know. */
  fit: boolean;
  /** They are written down for sure. */
  there: boolean;
}
let written: Drawn | null = null;
/** Where the drawings of a project were written, or are to be. */
function drawnFor(id: string, job: Job): Drawn {
  const values = [job, ...job.boards].flatMap((b: Large) => LARGE.map((key) => b[key]).filter(isSome));
  if (written?.id === id && values.every((value) => written!.values.includes(value))) return written;
  return (written = { id, key: newKey(id), values: [...new Set(values)], fit: drawingsFit(job), there: false });
}
const isSome = (value: unknown) => !!value && !(Array.isArray(value) && !value.length);

function recordsOf(recent: Recent, job: Job, typed: PartsList[], { key, values, fit, there }: Drawn): Records {
  const light = <T extends object>(b: T & Large) => ({ ...b, ...Object.fromEntries(LARGE.map((key) => [key, isSome(b[key]) ? values.indexOf(b[key]) : null])) });
  const records: Records = { about: recent, work: { job: { ...light(job), boards: job.boards.map(light) }, typed, drawings: key }, ...(there ? {} : { drawings: values }) };
  return fit ? records : spare(records);
}
/** Without the drawings, when there is no room for them. The parts stay: only their layers and units cannot be changed any more. */
function spare({ about, work: { job, ...rest }, drawings }: Records): Records {
  const all = [job, ...job.boards];
  const bare = <T extends Large>(b: T): T => ({ ...b, files: null, inventory: null });
  return { about: all.some((b) => b.files !== null) ? { ...about, withoutDrawings: true } : about,
    work: { job: { ...bare(job), boards: job.boards.map(bare) }, ...rest },
    ...(drawings ? { drawings: drawings.map((value, i) => (all.some((b) => b.library === i) ? value : null)) } : {}) };
}

const put = (db: IDBDatabase, id: string, { about, work, drawings }: Records) => write(db, (tx) => {
  tx.objectStore('about').put(about, id);
  tx.objectStore('work').put(work, id);
  if (!drawings) return;
  tx.objectStore('drawings').delete(drawingsOf(id));
  tx.objectStore('drawings').put(drawings, work.drawings);
});
/** Tells whether there was room for the drawings too. */
const putWhatFits = (db: IDBDatabase, id: string, records: Records) => (
  put(db, id, records).then(() => true, () => put(db, id, spare(records)).then(() => false)));

/** Writes a project down. While the database is open this begins within the call. */
export async function writeRecent(recent: Recent, job: Job, typed: PartsList[]): Promise<void> {
  const to = db ?? await open();
  const drawn = drawnFor(recent.id, job);
  const records = recordsOf(recent, job, typed, drawn);
  if (drawn.fit) drawn.fit = await putWhatFits(to, recent.id, records);
  else await put(to, recent.id, records);
  drawn.there = !!records.drawings || await get(to.transaction('drawings'), 'drawings', drawn.key, 'getKey') !== undefined;
  // Another tab threw them away, or put its own there.
  if (!drawn.there) await writeRecent(recent, job, typed);
}

const HASTY = 'nestbolt.recent ';
// JSON knows no sets, and no number for a box that was emptied.
const pack = (_: string, value: unknown) => (value instanceof Set ? { $set: [...value] } : Number.isNaN(value) ? { $nan: true } : value);
const unpack = (_: string, value: any) => (Array.isArray(value?.$set) ? new Set(value.$set) : value?.$nan === true ? NaN : value);
/** Writes a project down as the page closes. The database may not get to it: Chromium drops a write that waits to hear how
 * much room there is, which it asks when none came for half a minute. This storage has little room, but takes it at once. */
export function writeInHaste(recent: Recent, job: Job, typed: PartsList[]) {
  try {
    localStorage.setItem(HASTY + recent.id, JSON.stringify(recordsOf(recent, job, typed, drawnFor(recent.id, job)), pack));
  } catch { /* no room: the database may have it all the same */ }
}
/** Moves what was written in haste into the database. */
async function settle(db: IDBDatabase) {
  let keys: string[] = [];
  try { keys = Object.keys(localStorage).filter((key) => key.startsWith(HASTY)); } catch { /* a browser that stores nothing */ }
  for (const key of keys) {
    const id = key.slice(HASTY.length);
    let records: Records | null = null;
    try { records = JSON.parse(localStorage.getItem(key)!, unpack); } catch { /* it was cut short */ }
    const there = await get(db.transaction('about'), 'about', id);
    try { if (records && !(there?.at >= records.about.at)) await putWhatFits(db, id, records); } catch { continue; /* it waits here for more room */ }
    localStorage.removeItem(key);
  }
}

async function ready(): Promise<IDBDatabase> {
  const db = await open();
  await settle(db);
  return db;
}

export async function readRecent(id: string): Promise<Kept | null> {
  const tx = (await ready()).transaction(STORES);
  const [recent, work] = await Promise.all([get(tx, 'about', id), get(tx, 'work', id)]);
  const drawings = work && await get(tx, 'drawings', work.drawings);
  if (recent?.version !== 1 || !drawings) return null;
  // What was not written, by an earlier copy of the app or for its size, is as in an empty project.
  const whole = <T extends object>(empty: object, b: T) => ({ ...empty, ...Object.fromEntries(Object.entries(b).flatMap(([key, value]) => (
    !(LARGE as readonly string[]).includes(key) ? [[key, value]] : value === null ? [] : [[key, drawings[value]]]))) }) as T;
  const empty = emptyJob();
  const job = whole<Job>(empty, work.job);
  written = { id, key: work.drawings, values: drawings, fit: !recent.withoutDrawings, there: true };
  return { recent, typed: work.typed, job: { ...job, id, boards: job.boards.map((b) => whole(boardOf(empty), b)) } };
}

/** What is said of each of them, the newest first. */
export async function listRecent(): Promise<Recent[]> {
  const about = (await ready()).transaction('about').objectStore('about').getAll();
  await new Promise((resolve, reject) => { about.onsuccess = resolve; about.onerror = () => reject(about.error); });
  return (about.result as Recent[]).filter((r) => r.version === 1).sort((a, b) => b.at - a.at);
}

export async function dropRecent(ids: string[]): Promise<void> {
  if (!ids.length) return;
  if (written && ids.includes(written.id)) written = null;
  await write(await ready(), (tx) => { for (const store of STORES) for (const id of ids) tx.objectStore(store).delete(store === 'drawings' ? drawingsOf(id) : id); });
  try { for (const id of ids) localStorage.removeItem(HASTY + id); } catch { /* a browser that stores nothing */ }
}
