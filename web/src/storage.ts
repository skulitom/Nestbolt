// Saved projects stay in this browser (IndexedDB); nothing is uploaded. Those that nobody saved are in recent.ts.
import { nextName } from './project-state';
import type { Pricing, Project, SheetPreset } from './types';
import type { Unit } from './units';

const DB = 'nestbolt';
const STORE = 'projects';

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(DB, 1);
    request.onupgradeneeded = () => request.result.createObjectStore(STORE, { keyPath: 'name' });
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

async function run<T>(mode: IDBTransactionMode, body: (store: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const db = await open();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE, mode);
    const request = body(tx.objectStore(STORE));
    // Stored only once the transaction completes: a full disk can still abort it after the request succeeds.
    tx.oncomplete = () => { db.close(); resolve(request.result); };
    tx.onabort = () => { db.close(); reject(tx.error ?? new Error('the browser stopped saving')); };
  });
}

export interface SavedInfo { name: string; savedAt: string; parts: number }
const infoOf = ({ name, savedAt, request, boards = [] }: Project): SavedInfo => (
  { name, savedAt, parts: [{ request }, ...boards].reduce((n, b) => n + b.request.parts.length, 0) });

/**
 * Saves a project under its name. When another project has that name, one that was not saved at `mine`, nothing is written
 * and the answer is what is in the way. `then` says what to do about it: replace it, or keep both under different names.
 */
export async function saveProject(project: Project, mine?: string, then: 'ask' | 'replace' | 'both' = 'ask'): Promise<{ saved: SavedInfo } | { taken: SavedInfo }> {
  let result: { saved: SavedInfo } | { taken: SavedInfo };
  await run('readwrite', (store) => {
    const put = (p: Project) => { result = { saved: infoOf(p) }; store.put(p); };
    const there: IDBRequest<Project | undefined> = store.get(project.name);
    there.onsuccess = () => {
      if (!there.result || there.result.savedAt === mine || then === 'replace') put(project);
      else if (then === 'ask') result = { taken: infoOf(there.result) };
      else {
        const names = store.getAllKeys();
        names.onsuccess = () => put({ ...project, name: nextName(project.name, names.result as string[]) });
      }
    };
    return there;
  });
  if ('saved' in result!) tell(result.saved.name, result.saved.savedAt);
  return result!;
}

export const loadProject = (name: string) => run<Project | undefined>('readonly', (s) => s.get(name));

/** Deletes a saved project, and hands it over so that it can be put back. */
export async function deleteProject(name: string): Promise<Project | undefined> {
  const project = await run<Project | undefined>('readwrite', (store) => {
    const there = store.get(name);
    there.onsuccess = () => store.delete(name);
    return there;
  });
  tell(name, null);
  return project;
}

/** The saved projects, the newest first. They are read one after the other: with their drawings they are large. */
export async function listProjects(): Promise<SavedInfo[]> {
  const all: SavedInfo[] = [];
  await run('readonly', (store) => {
    const cursor = store.openCursor();
    cursor.onsuccess = () => {
      if (!cursor.result) return;
      all.push(infoOf(cursor.result.value));
      cursor.result.continue();
    };
    return cursor;
  });
  return all.sort((a, b) => b.savedAt.localeCompare(a.savedAt));
}

// What is said to be saved in one tab can be deleted or replaced in another.
const others = typeof BroadcastChannel === 'undefined' ? null : new BroadcastChannel('nestbolt.projects');
let told: ((name: string, savedAt: string | null) => void) | null = null;
function tell(name: string, savedAt: string | null) { told?.(name, savedAt); others?.postMessage({ name, savedAt }); }
/** Calls back whenever a project is saved or deleted (then `savedAt` is null), here or in another tab. */
export function watchProjects(back: (name: string, savedAt: string | null) => void) {
  told = back;
  if (others) others.onmessage = ({ data }) => back(data.name, data.savedAt);
}

const PRESETS_KEY = 'nestbolt.customSheetPresets.v1';
const PRICING_KEY = 'nestbolt.shopPricing.v1';

export function loadSheetPresets(): SheetPreset[] {
  try {
    const raw = localStorage.getItem(PRESETS_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter((p) => p && typeof p.label === 'string' && p.w > 0 && p.h > 0) : [];
  } catch { return []; }
}

export function saveSheetPresets(presets: SheetPreset[]) {
  try { localStorage.setItem(PRESETS_KEY, JSON.stringify(presets)); } catch { /* ignore storage restrictions */ }
}

export function loadShopPricing(): Pricing {
  try {
    const raw = localStorage.getItem(PRICING_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === 'object' ? parsed : {};
  } catch { return {}; }
}

export function saveShopPricing(pricing: Pricing) {
  try { localStorage.setItem(PRICING_KEY, JSON.stringify(pricing)); } catch { /* ignore storage restrictions */ }
}

const UNITS_KEY = 'nestbolt.units.v1';

/** The display unit last chosen with the switch, if any. */
export function loadUnit(): Unit | null {
  try {
    const raw = localStorage.getItem(UNITS_KEY);
    return raw === 'mm' || raw === 'in' ? raw : null;
  } catch { return null; }
}

export function saveUnit(unit: Unit) {
  try { localStorage.setItem(UNITS_KEY, unit); } catch { /* ignore storage restrictions */ }
}
