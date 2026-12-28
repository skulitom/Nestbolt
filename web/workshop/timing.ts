import type { CuttingCheck } from './review.js';

type Submission = {
  elapsedMs: number | null;
  outcome?: CuttingCheck;
  problem?: 'unverified file' | 'stopped' | 'skipped';
};
export type Attempt = Submission & { checks: number; firstCheck?: Submission };
export type Session = 'operator' | 'practice' | 'automated' | '';
export type Help = 'alone' | 'assisted' | '';

export const now = () => ({ wall: Date.now(), monotonic: performance.now() });
export type Start = ReturnType<typeof now>;

/** The original local download's timestamp excludes the time to switch tabs and choose it.
 * Never score an earlier download, a future timestamp or a clock change as an instant win. */
export function elapsed(start: Start, modified: number, end: Start): number | null {
  const duration = modified - start.wall;
  if (!Number.isFinite(duration) || duration <= 0 || modified > end.wall
    || Math.abs((end.wall - start.wall) - (end.monotonic - start.monotonic)) > 2000) return null;
  return duration;
}

export function time(ms: number) {
  const seconds = Math.floor(ms / 1000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}

export function grade(first: Attempt | undefined, session: Session, help: Help) {
  if (session !== 'operator' || !help) return 'Unscored';
  if (!first?.outcome || first.outcome.differences || first.checks !== 1 || help === 'assisted') return 'Target missed';
  if (first.elapsedMs === null || first.elapsedMs <= 0 || !Number.isFinite(first.elapsedMs)) return 'Timing unavailable';
  return first.elapsedMs < 300_000 ? 'Target met' : 'Target missed';
}
