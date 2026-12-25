import { UNTITLED } from './export-names.js';
import { boardsOf, sameWork } from './job.js';
import type { Job } from './job.js';
import { listTitle } from './parts-list.js';
import type { PartsList } from './types.js';

/** How the project on the page stands to what was saved of it. */
export type SaveState = 'untouched' | 'unsaved' | 'saved' | 'file' | 'changed';
/** Beside its name. An empty project and an example have nothing to say. */
export const STATE_TEXT: Record<SaveState, string> = {
  untouched: '', unsaved: 'Not saved yet', saved: 'Saved', file: 'Saved as a file', changed: 'Changed since you saved' };

/** What a project is compared with. A job is null when only this much is known of it: that the project was changed since. */
export interface Marks {
  /** As it was before anybody did something to it: empty, or an example. */
  begun?: Job;
  /** The saved project that it was opened from or saved as. It is `gone` when that was deleted, or another has its name now. */
  saved?: { name: string; savedAt: string; job: Job | null; gone?: boolean };
  /** As it was last saved as a file, or opened from one. */
  file?: Job | null;
}

export function stateOf(job: Job, { begun, saved, file }: Marks = {}): SaveState {
  const there = !!saved && !saved.gone;
  if (there && saved.job && sameWork(job, saved.job)) return 'saved';
  if (file && sameWork(job, file)) return 'file';
  if (begun && sameWork(job, begun)) return 'untouched';
  return there || file !== undefined ? 'changed' : 'unsaved';
}

/** A project that the browser keeps although nobody saved it: what is said of it before it is opened. */
export interface Recent {
  id: string;
  /** The form it is written in. A page that knows only another form leaves it alone. */
  version: 1;
  name: string;
  /** Its drawings and lists. */
  from: string[];
  parts: number;
  /** Lists that were typed and not used. */
  typed: number;
  /** When it was last written down, in milliseconds. */
  at: number;
  state: SaveState;
  saved?: { name: string; savedAt: string };
  /** A search was running. */
  searching?: boolean;
  /** Its drawings are too large to be kept with it. */
  withoutDrawings?: boolean;
}

export function describe(job: Job, id: string, typed: PartsList[], marks: Marks | undefined, searching: boolean, at = Date.now()): Recent {
  const boards = boardsOf(job);
  const { saved } = marks ?? {};
  return { id, version: 1, name: job.name, at, state: stateOf(job, marks), typed: typed.length,
    parts: boards.reduce((n, b) => n + b.request.parts.length, 0),
    from: [...new Set([...boards.flatMap((b) => b.library?.parts.map((p) => listTitle(p.source.split('#')[0])) ?? []), ...typed.map((l) => listTitle(l.name))])],
    ...(saved && !saved.gone ? { saved: { name: saved.name, savedAt: saved.savedAt } } : {}), ...(searching ? { searching } : {}) };
}

/** What `describe` wrote down of the marks, for the project as it comes back. */
export function marksOf({ state, saved }: Recent, job: Job): Marks {
  return { ...(state === 'untouched' ? { begun: job } : {}),
    ...(saved ? { saved: { ...saved, job: state === 'saved' ? job : null } } : {}),
    ...(state === 'file' ? { file: job } : state === 'changed' && !saved ? { file: null } : {}) };
}

/** Nothing of it is worth keeping: it is as empty as it began. */
export const isNothing = (r: Recent) => r.state === 'untouched' && !r.parts && !r.typed;
/** Whether something would be lost with it. What is saved in this browser is found among the saved projects. */
export const isWork = (r: Recent) => r.typed > 0 || (r.parts > 0 && r.state !== 'saved' && r.state !== 'untouched');

/** What would be lost with it, after its name; empty when somebody has it in a file. */
export const lossOf = ({ state, typed }: Pick<Recent, 'state' | 'typed'>): string => (
  state === 'changed' ? 'has changes that were not saved' : state === 'unsaved' ? 'was not saved' : typed ? 'has a typed list that is not used yet' : '');

export const MOST_RECENT = 10;
/** Which of them have to go. The project of an open tab stays, and does not count. */
export const surplus = (all: Recent[], open: ReadonlySet<string>): string[] => all.filter((r) => !open.has(r.id))
  .sort((a, b) => Number(isWork(b)) - Number(isWork(a)) || b.at - a.at).slice(MOST_RECENT).map((r) => r.id);

/** What a second project is called when the first has its name: "Lamp 2" beside "Lamp", and then "Lamp 3". The number of
 * an "Order 4711" is part of its name. */
export function nextName(name: string, taken: readonly string[]): string {
  const counted = /^(.*\S) \d+$/.exec(name)?.[1];
  const base = counted !== undefined && taken.includes(counted) ? counted : name;
  let n = 2;
  while (taken.includes(`${base} ${n}`)) n++;
  return `${base} ${n}`;
}

/** "today at 14:32", "yesterday at 18:02", "12 December". */
export function when(at: number, now = new Date()): string {
  const then = new Date(at);
  const midnight = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((midnight(now) - midnight(then)) / 86_400_000);
  const time = then.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
  return days === 0 ? `today at ${time}` : days === 1 ? `yesterday at ${time}`
    : then.toLocaleDateString('en-GB', { day: 'numeric', month: 'long', ...(then.getFullYear() === now.getFullYear() ? {} : { year: 'numeric' }) });
}

export const partsText = (n: number) => `${n} ${n === 1 ? 'part' : 'parts'}`;
/** The project at the start of a sentence. */
export const called = (name: string) => (name.trim() && name !== UNTITLED ? `“${name}”` : 'Your project');
/** The first of its drawings, to tell one "Untitled project" from another. */
export const madeOf = ({ from }: Pick<Recent, 'from'>) => (
  from.length > 3 ? `${from.slice(0, 2).join(', ')} and ${from.length - 2} more` : from.join(', '));
