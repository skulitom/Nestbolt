import { asksTheSame, layoutOf, same, withLayout, withReport } from './job.js';
import type { Job } from './job.js';
import type { CheckReport, Layout } from './types.js';

/** The job and the steps around it. A step is the whole job as it was, made of references to what did not change. */
export interface History {
  past: Job[];
  present: Job;
  /** What was undone, the next to redo first. */
  future: Job[];
  /** What made the present step, while more of the same would still belong to it. */
  by?: object;
}

const STEPS = 100;

export const begin = (present: Job): History => ({ past: [], present, future: [] });

/**
 * The job after a change. Changes in a row that name the same `by` are one step: the keys typed in a box, a key held
 * down, an example and its nest. A change that leaves everything as it was is no step, and neither is typing that ends
 * where it began.
 */
export function record(history: History, to: Job, by?: object): History {
  const { past, present, future } = history;
  const earlier = [...past].reverse().concat(future);
  const before = by && by === history.by ? past[past.length - 1] : undefined;
  // The 1 of a 12 was never wanted: the layout follows from the whole step, unless this very change made one.
  const next = before && same(layoutOf(to), layoutOf(present))
    ? withLayout(before, { ...to, ...layoutOf(before) }, earlier) : withLayout(present, to, earlier);
  const unchanged = (job: Job) => same({ ...next, id: job.id }, job);
  if (before && unchanged(before)) return { past: past.slice(0, -1), present: before, future: [] };
  // An empty job in place of an empty one: nothing to undo, but its boxes start afresh.
  if (unchanged(present)) return next.id === present.id ? history : { ...history, present: next };
  return { past: before ? past : [...past, present].slice(-STEPS), present: next, future: [], by };
}

/** Something builds on the job as it is now, such as a search: what comes next is a step of its own, even in the same box. */
export const close = (history: History): History => ({ ...history, by: undefined });

export function undo({ past, present, future }: History): History | null {
  return past.length ? { past: past.slice(0, -1), present: past[past.length - 1], future: [present, ...future] } : null;
}

export function redo({ past, present, future: [next, ...future] }: History): History | null {
  return next ? { past: [...past, present], present: next, future } : null;
}

/** Something that was learnt about the job and changes nothing in it is no step: every step knows it. */
export const learn = (history: History, told: (job: Job) => Job): History => (
  { ...history, past: history.past.map(told), present: told(history.present), future: history.future.map(told) });

/** Give the validator's answer to every step that has this layout. */
export const settle = (history: History, layout: Layout, report: CheckReport): History => (
  learn(history, (job) => (job.result?.layout === layout ? { ...job, result: withReport(job.result, report) } : job)));

/** A layout for `asked`, found after the job had gone on to ask for something else: it becomes the step it would have
 * been. Undo leads to it, and so does putting the request back. */
export function file(history: History, asked: Job, nested: (job: Job) => Job): History {
  const { past } = history;
  const at = past.map((job) => job.id === asked.id && asksTheSame(job, asked)).lastIndexOf(true);
  return at < 0 ? history : { ...history, past: [...past.slice(0, at + 1), nested(past[at]), ...past.slice(at + 1)].slice(-STEPS) };
}
