import { issues, type CuttingCheck } from './review.js';

export type Submission = {
  elapsedMs: number | null;
  outcome?: CuttingCheck;
  problem?: 'unverified file' | 'stopped' | 'skipped';
  issue?: keyof typeof issues;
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

export function resultText(check: Submission) {
  if (check.issue) return issues[check.issue];
  if (check.problem === 'stopped') return 'Stopped before submitting a ZIP';
  if (check.problem === 'skipped') return 'Skipped';
  if (!check.outcome) return 'Could not verify the ZIP';
  const { counts, differences, pieces } = check.outcome;
  if (!differences) return `${pieces} pieces · All counts match`;
  const mismatch = `${differences} ${differences === 1 ? 'design differs' : 'designs differ'} from the order`;
  return counts.every(n => n === 1) ? `One copy of each design · ${mismatch}` : mismatch;
}

export function grade(first: Attempt | undefined, session: Session, help: Help) {
  if (session !== 'operator' || !help) return 'Unscored';
  if (!first?.outcome || first.outcome.differences || first.checks !== 1 || help === 'assisted') return 'Target missed';
  if (first.elapsedMs === null || first.elapsedMs <= 0 || !Number.isFinite(first.elapsedMs)) return 'Timing unavailable';
  return first.elapsedMs < 300_000 ? 'Target met' : 'Target missed';
}

export function explainGrade(first: Attempt, session: Session, help: Help) {
  const decision = grade(first, session, help);
  if (!session || !help) return 'Choose the run type and help received to see the first-order result.';
  if (decision === 'Unscored') return 'Only first attempts by workshop operators count toward the goal.';
  if (decision === 'Timing unavailable') return 'The ZIP matches, but its download time could not be confirmed.';
  if (decision === 'Target met') return 'The first ZIP matched in under five minutes without help.';
  const reasons = [];
  if (first.checks > 1) reasons.push('The first ZIP did not pass. A retry cannot replace it.');
  else if (!first.outcome || first.outcome.differences) reasons.push('The first order ended without a matching ZIP.');
  else if (first.elapsedMs !== null && first.elapsedMs >= 300_000) reasons.push('The first ZIP took five minutes or longer.');
  if (help === 'assisted') reasons.push('Help was needed on the first order.');
  return reasons.join(' ');
}
