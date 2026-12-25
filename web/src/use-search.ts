import { useRef, useState } from 'preact/hooks';
import { fitting, keptLayout, placementKey } from './edit';
import { Portfolio, validate } from './engine';
import { searchNote } from './fill-count';
import { asksTheSame } from './job';
import type { Job } from './job';
import { cutToLength, piecesSoFar, wholeRolls } from './rolls';
import { betterResult, missingCopies, replacesShown } from './scoring';
import type { Layout, NestRequest, NestResult } from './types';
import { sentence } from './use-app';
import type { AppState } from './use-app';
import type { Editing } from './use-editing';
import { workersFor } from './worker-policy';

/** The search for a layout: what it has shown so far, and how it is started and stopped. */
export function useSearch(app: AppState, { setSelected, dropDraft }: Editing) {
  const { now, change, close, file, stay, setBusy, setError, setProblem, setEditNote, unit } = app;
  const [runSeconds, setRunSeconds] = useState(30);
  const [progress, setProgress] = useState<{ elapsed: number; best: number | null }>({ elapsed: 0, best: null });
  const [live, setLive] = useState<{ layout: Layout; material: number; missing: number } | null>(null);
  const portfolio = useRef<Portfolio | null>(null);
  /** Stop was pressed with a usable layout on screen: keep that layout. */
  const keepShown = useRef(false);

  /** Search for a layout. The job stays as it is until there is one, which is one step; or a part of the step `by` made. */
  async function run(by?: object) {
    const asked = now();
    const { library: lib, seconds: budget, workers, seed, repeatable } = asked;
    // Of a roll, as much as there is.
    const req = wholeRolls(asked, 0);
    if (!lib) return;
    const here = stay();
    if (!by) close();
    // Locked parts stay where they are; the search places the other copies around them.
    const base = asked.result && asked.locked.size ? keptLayout(asked.result.layout, asked.locked) : asked.kept;
    const keep = base ? fitting(base, req) : null;
    const done = keep?.sheets.filter((s) => asked.cut.has(s.id)).map((s) => s.id) ?? [];
    const task: NestRequest = keep?.placements.length ? { ...req, keep, ...(done.length ? { cut_sheets: done } : {}) } : req;
    setError(null); setEditNote(null); setSelected(null); dropDraft();
    setBusy('Nesting…');
    const started = performance.now();
    let best: number | null = null;
    // The best layout any worker has shown so far, drawn at most four times a second.
    let shown: { layout: Layout; material: number; missing: number } | null = null;
    const tick = setInterval(() => {
      setProgress({ elapsed: (performance.now() - started) / 1000, best });
      setLive(shown);
    }, 250);
    setRunSeconds(budget);
    setLive(null);
    portfolio.current = new Portfolio();
    keepShown.current = false;
    try {
      const r: NestResult = await portfolio.current.run(lib, task, { seconds: budget, seed, workers: workersFor(lib, req, workers), repeatable, live: 0.5 },
        (_w, _t, material, layout) => {
          // A fuller sheet uses more material, and a preview around locked parts or on a sheet to use first can lack
          // copies: there the figure is the shown layout's.
          const ofShown = task.mode !== 'all' || !!task.keep || task.sheets.some((s) => s.use_first);
          if (!ofShown && (best === null || material < best)) best = material;
          if (layout && (!shown || replacesShown({ layout, material }, shown, lib, task))) {
            shown = { layout, material, missing: missingCopies(layout, task) };
            if (ofShown) best = material;
          }
        }).catch(async (e) => {
          // Stopped for the layout on screen, or the search failed after showing one: keep it.
          if (!shown || (String(e).includes('cancelled') && !keepShown.current)) throw e;
          // Drawn before the search's own final check, so the validator reads it first, as for an edited layout.
          const report = await validate(lib, task, shown.layout);
          if (!report.valid) throw e;
          return { layout: shown.layout, validation: report, seed, seconds: (performance.now() - started) / 1000, repeatable: false,
            parts_in_holes: 0, common_line: report.common_line ?? null, lead_in: report.lead_in ?? null, cut_off: report.cut_off };
        });
      if (!here()) return;
      // Locked placements stay the objects the app holds: reading numbers back
      // from the engine can change a coordinate in its last binary digit.
      const own = new Map((task.keep?.placements ?? []).map((p) => [placementKey(p), p]));
      if (own.size) r.layout = { ...r.layout, placements: r.layout.placements.map((p) => own.get(placementKey(p)) ?? p) };
      const nested = (j: Job): Job => ({ ...j, request: cutToLength(j, r.layout, [...(r.cut_off ?? []), ...piecesSoFar(j, lib, r.layout)], unit), result: r, edited: false, kept: null, locked: new Set(own.keys()), cut: new Set(done) });
      const before = now();
      if (!asksTheSame(before, asked)) {
        file(asked, nested);
        setError('The parts or settings changed during the search. Undo leads back to the layout it found; Nest searches for the job as it is now.');
      } else if (task.keep && before.result?.validation.valid && betterResult(before.result, r, req.mode)) {
        // The layout before this run already holds the same parts around the same locks.
        const note = r.unsupported && searchNote(r.unsupported, r.algorithm);
        setEditNote(`The search found no better layout around the locked parts, so the layout is unchanged.${note ? ` ${note}` : ''}`);
      } else change(nested, by);
    } catch (e) {
      if (!here()) return;
      setProblem({ text: String(e).includes('cancelled') ? 'Cancelled.' : sentence(e), left: now().result });
    } finally {
      clearInterval(tick);
      portfolio.current = null;
      setBusy(null);
      setLive(null);
      setProgress({ elapsed: 0, best: null });
    }
  }

  // Around locked parts, or on a sheet to use first, a search can show a layout before every copy has a place; the
  // validator would refuse it.
  const usable = !!live && !live.missing;
  function stop() { keepShown.current = usable; portfolio.current?.stop(); }
  /** Another job takes the place of this one: a search that is running ends without a layout. */
  function leave() { keepShown.current = false; portfolio.current?.stop(); }

  return { run, stop, leave, live, usable, progress, runSeconds };
}
export type Search = ReturnType<typeof useSearch>;
