// Which project this tab has. A reload finds it again by the id in the tab's sessionStorage, and a lock says to the
// other tabs that it is on screen here (Web Locks). Without locks, as on a page that is not served securely, every tab
// takes the last projects to be open nowhere.
import { newId } from './job';
import { readRecent } from './recent';
import type { Kept } from './recent';
import { webToolHost } from './webtool';

const KEY = 'nestbolt.tab';
/** The project that this tab had, and when it was last written down; null in a new tab. */
export function lastHere(): { id: string; at: number } | null {
  try {
    const last = JSON.parse(sessionStorage.getItem(KEY) ?? 'null');
    return typeof last?.id === 'string' ? last : null;
  } catch { return null; }
}
export function remember(last: { id: string; at: number } | null) {
  try {
    if (last) sessionStorage.setItem(KEY, JSON.stringify(last));
    else sessionStorage.removeItem(KEY);
  } catch { /* a browser that stores nothing says so when the project is written down */ }
}

const PREFIX = 'nestbolt.project ';
let held: { id: string; release: () => void } | null = null;

/** Asks for the lock of a project, and gives what releases it, or null. */
const ask = (id: string, options: LockOptions) => new Promise<(() => void) | null>((done) => {
  navigator.locks.request(PREFIX + id, options, (lock) => (lock ? new Promise<void>((release) => done(release)) : done(null)))
    // A browser that gives no locks at all: nothing is known of other tabs.
    .catch((e) => done(e?.name === 'AbortError' ? null : () => {}));
});
async function take(id: string, wait: number) {
  if (!navigator.locks) return () => {};
  const free = await ask(id, { ifAvailable: true });
  if (free || !wait) return free;
  const patience = new AbortController();
  setTimeout(() => patience.abort(), wait);
  // On a busy computer the patience can end before an answer that is on its way, so it is asked for once more.
  return await ask(id, { signal: patience.signal }) ?? ask(id, { ifAvailable: true });
}

let last: Promise<unknown> = Promise.resolve();
/** Makes a project this tab's, in place of the one it had. False when another tab has it, for longer than `wait`
 * milliseconds: then this one keeps its own. */
export function hold(id: string, wait = 0): Promise<boolean> {
  const next = last.then(async () => {
    if (held?.id === id) return true;
    const release = await take(id, wait);
    if (!release) return false;
    held?.release();
    held = { id, release };
    return true;
  });
  last = next;
  return next;
}

/** The projects that some tab has on screen, this one's among them. */
export async function openInTabs(): Promise<Set<string>> {
  const { held: locks = [] } = await navigator.locks?.query().catch(() => ({ held: [] })) ?? {};
  return new Set([...locks.flatMap(({ name }) => (name?.startsWith(PREFIX) ? [name.slice(PREFIX.length)] : [])), ...(held ? [held.id] : [])]);
}

/** What a reloaded tab starts with: its project, as it was last written down. */
export interface Restored extends Kept {
  /** Another tab has it: this one was duplicated, and goes on with a copy of its own. */
  copy: boolean;
  /** Its last changes could not be written down. */
  behind: boolean;
}
export async function bringBack(): Promise<Restored | null> {
  const last = lastHere();
  // In the window of LightBurn or MillMage every visit is for another design.
  if (!last || webToolHost(navigator.userAgent)) return null;
  // The page that is going away can have the lock for a moment longer.
  const mine = await hold(last.id, 700);
  const kept = await readRecent(last.id).catch(() => null);
  if (!kept) return null;
  if (mine) return { ...kept, copy: false, behind: kept.recent.at !== last.at };
  const id = newId();
  await hold(id);
  return { ...kept, job: { ...kept.job, id }, copy: true, behind: false };
}
