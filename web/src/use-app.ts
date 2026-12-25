import { useMemo, useRef, useState } from 'preact/hooks';
import { fitting } from './edit';
import { partSize } from './fit';
import { blankSheet, emptyJob, emptyRequest } from './job';
import type { Job } from './job';
import { PALETTE } from './preview';
import { chosen, startingSheet } from './sheet-sizes';
import { loadUnit, saveUnit } from './storage';
import type { LibraryPart, NestRequest, NestResult, RequestPart, RequestSheet } from './types';
import { lengthText, sizeText, unitFromAddress, withUnit } from './units';
import type { Unit } from './units';
import { useJob } from './use-job';
import { parseBedSize } from './webtool';

export const messageOf = (e: unknown) => (e instanceof Error ? e.message : String(e));
/** A message that another sentence can follow. */
export const sentence = (e: unknown) => messageOf(e).replace(/([^.!?])$/, '$1.');
/** A browser says nothing when the file picked is the one that a box already names. */
export const emptyBox = (e: Event) => { (e.target as HTMLInputElement).value = ''; };
export const cores = Math.max(1, Math.min(8, (navigator.hardwareConcurrency || 2) - 1));

/** Said under the header, about the project as a whole. */
export interface News {
  text: string;
  /** A question waits for one of its answers, and a problem says what to do. Without a look it is news. */
  look?: 'question' | 'problem';
  /** The answers, or the way back or on. */
  ways?: { label: string; go: () => void }[];
  /** The next change does not take it away. */
  stays?: boolean;
}

/** What every part of the page shares: the job and the ways to change it, the unit, what is going on, and what a part is called. */
export function useApp(first?: Job) {
  const { job, now, change: record, close, settle, learn, file, canUndo, canRedo, go } = useJob(() => {
    if (first) return first;
    const bed = parseBedSize(location.search);
    return { ...emptyJob(), ...(bed ? { ...startingSheet(null), request: emptyRequest(blankSheet(bed.width_mm, bed.height_mm)) } : {}), workers: Math.min(4, cores) };
  });
  const { library, request, locked, board } = job;

  // What is only on screen, and no part of the job.
  // The address's units (LightBurn's {units}) win at load; otherwise the switch's last choice, then millimetres.
  const [unit, setUnit] = useState<Unit>(() => unitFromAddress(location.search) ?? loadUnit() ?? 'mm');
  const chooseUnit = (next: Unit) => { setUnit(next); saveUnit(next); };
  const [busy, showBusy] = useState<string | null>(null);
  // A paste can arrive in the same event turn as a file hand-over, before the busy UI renders.
  const busyNow = useRef(false);
  function setBusy(activity: string | null) {
    busyNow.current = activity !== null;
    showBusy(activity);
  }
  /** What went wrong last. `left` is the layout that a search without a result left as it was. */
  const [problem, setProblem] = useState<{ text: string; left?: NestResult | null } | null>(null);
  const setError = (text: string | null) => setProblem(text ? { text } : null);
  const error = problem && (problem.left && problem.left === job.result ? `${problem.text} Your layout is as it was before.` : problem.text);
  /** Said under the result until the next change. */
  const [editNote, setEditNote] = useState<string | null>(null);
  const [news, say] = useState<News | null>(null);

  /** The layout on screen. A search or an import leaves the job alone until it has something, so its layout is only out of sight. */
  const result = busy ? null : job.result;
  /** Locked parts of a layout that was set aside, as far as the parts list still asks for them. */
  const kept = useMemo(() => {
    const fits = job.kept && fitting(job.kept, request);
    return fits?.placements.length ? fits : null;
  }, [job.kept, request]);
  /** How many parts the next search leaves where they are. */
  const keeping = job.result ? locked.size : kept?.placements.length ?? 0;

  const colors = useMemo(() => new Map((library?.parts ?? []).map((p, i) => [p.id, PALETTE[i % PALETTE.length]])), [library]);
  const partText = (p: LibraryPart) => sizeText(...partSize(p), unit);
  const part = (id: string) => library?.parts.find((p) => p.id === id);
  /** The drawing's own element name ("front", "bracket") when it has one. */
  const label = (id: string) => {
    const name = part(id)?.source.split('#')[1]?.split(':')[0];
    return name && !/^(path|rect|circle|ellipse|polygon|g|use)-?\d*$/.test(name) ? `${name} (${id})` : id;
  };
  const totalCopies = request.parts.reduce((sum, p) => sum + p.quantity, 0);
  const only = request.sheets.length === 1 ? request.sheets[0] : null;
  const tooLarge = only?.roll ? `Too large for a roll ${withUnit(only.width_mm, unit)} wide` : only ? `Larger than the ${lengthText(only.width_mm, unit)} × ${withUnit(only.height_mm, unit)} sheet` : 'Larger than every sheet';
  /** In inch mode, a message from the engine that gives a length in millimetres. */
  const inMm = (text: string | null | undefined) => unit === 'in' && !!text && /\d\s*mm\b/.test(text);
  /** Boxes that keep what was typed or picked by themselves, such as a file's name, belong to one job and board. */
  const opened = `${job.id} ${board?.label ?? ''}`;

  // ---- Changes to the job: each is one step that Undo takes back ----

  /** Told whenever another job has taken the place of the one of before: by New, Open or an example, or because that was `undone`. */
  const replaced = useRef<(before: Job, undone: boolean) => void>(() => {});
  /** Every change goes through here. `by` joins several into one step; typing in a box needs none (history.ts). */
  function change(to: (job: Job) => Job, by?: object) {
    // They spoke of the layout and the project as they were.
    setEditNote(null);
    say((n) => (n?.stays ? n : null));
    const before = now();
    record(to, by);
    if (now().id !== before.id) replaced.current(before, false);
  }
  const set = (part: Partial<Job>) => change((j) => ({ ...j, ...part }));
  const update = (part: Partial<NestRequest>) => change((j) => ({ ...j, request: { ...j.request, ...part } }));
  const updatePart = (i: number, part: Partial<RequestPart>) => change((j) => (
    { ...j, request: { ...j.request, parts: j.request.parts.map((p, k) => (k === i ? { ...p, ...part } : p)) } }));
  const updateSheet = (i: number, sheet: Partial<RequestSheet>) => change((j) => (
    { ...j, origins: chosen(j.origins, j.request.sheets[i]?.id), request: { ...j.request, sheets: j.request.sheets.map((s, k) => (k === i ? { ...s, ...sheet } : s)) } }));

  /** Whether New or Open has not put another job in place of the one of now: work that takes a while is not for that one. */
  const stay = () => { const { id } = now(); return () => now().id === id; };
  /** Runs the work of a button, and shows what went wrong. */
  const guarded = (work: () => Promise<void>) => () => { work().catch((e) => setError(messageOf(e))); };

  return { job, now, change, replaced, set, close, settle, learn, file, canUndo, canRedo, go, stay, update, updatePart, updateSheet, guarded, news, say,
    unit, chooseUnit, busy, busyNow, setBusy, problem, setProblem, setError, error, editNote, setEditNote,
    result, kept, keeping, colors, partText, part, label, totalCopies, tooLarge, inMm, opened };
}
export type AppState = ReturnType<typeof useApp>;
