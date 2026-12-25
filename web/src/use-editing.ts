import { useEffect, useMemo, useRef, useState } from 'preact/hooks';
import { keysOn, nextRotation, placementKey, problems, reoriented, usedSheets, violating, withTransform } from './edit';
import { validate } from './engine';
import { same, withEdit } from './job';
import type { SheetEdit } from './preview';
import type { Layout, Placement, Transform } from './types';
import { nudgeStep } from './units';
import { messageOf } from './use-app';
import type { AppState } from './use-app';

/** Changes to the layout by hand: which part is chosen, moving, turning and locking parts, and the check of every new layout. */
export function useEditing(app: AppState) {
  const { job, now, change, set, settle, setError, result, names, label, unit } = app;
  const { library, request, locked, cut } = job;
  const [selected, setSelected] = useState<string | null>(null);
  const [draft, setDraft] = useState<{ key: string; ok: boolean } | null>(null);
  /** Live checks of a dragged part run one at a time, always on its latest position. */
  const drafting = useRef<{ busy: boolean; next: { key: string; transform: Transform } | null; round: number }>({ busy: false, next: null, round: 0 });

  function dropDraft() {
    drafting.current.next = null;
    drafting.current.round++;
    setDraft(null);
  }

  // ---- An edited layout is checked by the validator before it can be downloaded ----

  const pending = !!result?.validation.pending;
  /** The layout for which no answer came. */
  const [unanswered, setUnanswered] = useState<Layout | null>(null);
  const checking = pending && unanswered !== result?.layout;
  const inCheck = useRef(false);
  /** One check at a time, always of the layout on screen. Its answer goes to every step that has this layout. */
  function check() {
    const { library, request, result } = now();
    if (inCheck.current || !library || !result?.validation.pending) return;
    const { layout } = result;
    const ask = () => validate(library, request, layout);
    inCheck.current = true;
    setUnanswered(null);
    // An engine that stopped is replaced, so the second try is worth it.
    ask().catch(ask).then((report) => settle(layout, report), (e) => { setUnanswered(layout); setError(messageOf(e)); }).finally(() => {
      inCheck.current = false;
      if (now().result?.layout !== layout) check();
    });
  }
  useEffect(check, [job.result]);

  // ---- Changes by hand ----

  const placed = (key: string | null) => result?.layout.placements.find((p) => placementKey(p) === key);
  const wanted = (id: string) => request.parts.find((p) => p.id === id);
  function edit(layout: Layout, by?: object) {
    dropDraft();
    change((j) => withEdit(j, layout), by);
  }
  function move(key: string, next: (p: Placement) => Transform | null, by?: object) {
    const p = placed(key);
    if (!p || !result || locked.has(key)) return;
    const transform = next(p);
    if (transform && !same(transform, p.transform)) edit(withTransform(result.layout, key, transform), by);
  }
  const nudge = (key: string, dx: number, dy: number, by?: object) => move(key, (p) => (
    { ...p.transform, translation: [p.transform.translation[0] + dx, p.transform.translation[1] + dy] }), by);
  const turn = (key: string, direction: 1 | -1, fine = false, by?: object) => move(key, (p) => {
    const angle = nextRotation(wanted(p.part_id)?.rotations ?? { kind: 'list', degrees: [0] }, p.transform.rotation_radians, direction, fine);
    return library && angle !== p.transform.rotation_radians ? reoriented(library, p, angle, p.transform.mirrored) : null;
  }, by);
  const flip = (key: string) => move(key, (p) => (
    library && wanted(p.part_id)?.allow_mirror ? reoriented(library, p, p.transform.rotation_radians, !p.transform.mirrored) : null));
  const isCut = (key: string | null) => cut.has(placed(key)?.sheet_id ?? '');
  const toggleLock = (key: string) => {
    if (isCut(key)) return;
    const next = new Set(locked);
    if (!next.delete(key)) next.add(key);
    set({ locked: next });
  };
  /** Mark a sheet as cut, or take the mark back; its parts stay locked either way. */
  function toggleCut(sheet: string) {
    if (!result) return;
    const next = new Set(cut);
    if (!next.delete(sheet)) next.add(sheet);
    set({ cut: next, locked: new Set([...locked, ...keysOn(result.layout, next)]) });
  }
  const moveToSheet = (key: string, sheet: string) => {
    if (!result || locked.has(key)) return;
    edit(usedSheets({ ...result.layout, placements: result.layout.placements.map((p) => (placementKey(p) === key ? { ...p, sheet_id: sheet } : p)) }));
  };

  /** What a held key does is one step: every key press that is not a repeat begins another. */
  const held = useRef<object>({});
  function partKey(key: string, event: KeyboardEvent) {
    if (event.ctrlKey || event.metaKey) return;
    if (!event.repeat) held.current = {};
    const by = held.current;
    const step = nudgeStep(unit, event);
    const moves: Record<string, [number, number]> = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] };
    const k = event.key.toLowerCase();
    if (moves[event.key]) nudge(key, ...moves[event.key], by);
    else if (k === 'r') turn(key, event.shiftKey ? -1 : 1, event.altKey, by);
    else if (k === 'm') flip(key);
    else if (k === 'l') toggleLock(key);
    else if (k === 'escape') setSelected(null);
    else return;
    event.preventDefault();
  }

  /** The validator's answer for a part while it is dragged. */
  function checkDraft(key: string, transform: Transform) {
    const state = drafting.current;
    state.next = { key, transform };
    if (state.busy || !library || !result) return;
    const [lib, layout, round] = [library, result.layout, state.round];
    const pump = () => {
      const job = state.next;
      if (!job || state.round !== round) { state.busy = false; return; }
      state.next = null;
      state.busy = true;
      const moved = withTransform(layout, job.key, job.transform);
      validate(lib, request, moved)
        .then((report) => { if (state.round === round) setDraft({ key: job.key, ok: !violating(moved, report.violations).has(job.key) }); })
        .catch(() => undefined)
        .finally(pump);
    };
    pump();
  }

  const bad = useMemo(() => (result && !result.validation.valid ? violating(result.layout, result.validation.violations) : new Set<string>()), [result]);
  const issues = useMemo(() => (result && !result.validation.valid ? problems(result.validation.violations, result.layout, label) : []), [result, library, names]);
  const sheetEdit: SheetEdit | undefined = result ? { selected, locked, bad, draft, onSelect: setSelected,
    onMove: (key, transform) => move(key, () => transform), onDraft: checkDraft, onKey: partKey } : undefined;

  return { selected, setSelected, dropDraft, pending, checking, placed, wanted, turn, flip, isCut, toggleLock, toggleCut, moveToSheet, issues, sheetEdit };
}
export type Editing = ReturnType<typeof useEditing>;
