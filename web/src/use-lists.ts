import { useEffect, useMemo, useRef, useState } from 'preact/hooks';
import { hasCells, listFor } from './drafts';
import type { Book, Draft } from './drafts';
import { decodeList, readList } from './engine';
import type { Job } from './job';
import { everyPart, freeName, listTitle, TYPED, withList, withoutList } from './parts-list';
import type { ListReading } from './parts-list';
import type { PartsList } from './types';
import { MM_PER_INCH } from './units';
import type { AppState } from './use-app';

/** What a job has besides the lists that are used in it. */
interface Theirs {
  /** By their names. */
  drafts: Record<string, Draft>;
  /** The list in the window, and which window it is: each begins afresh. */
  shown: { name: string; turn: number } | null;
  /** What comes into the window after it: files that were dropped together, and lists that others were put before. */
  queue: (File | string)[];
  /** The list that was discarded last, and the job as it was then. */
  gone: { draft: Draft; from: Job } | null;
}
const NOTHING: Theirs = { drafts: {}, shown: null, queue: [], gone: null };
/** Of a project that was kept with the lists typed for it. */
const withTyped = (typed: PartsList[] = []): Theirs => (
  { ...NOTHING, drafts: Object.fromEntries(typed.map((list) => [list.name, { list, book: null, state: 'typed' }])) });

/** The list window: which list is in it, and the lists that are not part of the job as they are. What is typed stays
 * with its job, so that Undo after New brings it back; a file that was only looked at can be opened again. */
export function useLists(app: Pick<AppState, 'job' | 'now' | 'change' | 'stay' | 'busyNow' | 'unit'> & {
  fail: (file: string, message: string) => void;
  /** Typed lists that the first job comes with. */
  typed?: PartsList[] }) {
  const { job, now, change, stay, busyNow, unit, fail } = app;
  const [, draw] = useState<Record<string, Theirs>>({});
  /** By the id of the job. A file that took a while to read finds the lists as they are by then. */
  const latest = useRef<Record<string, Theirs>>({ [job.id]: withTyped(app.typed) });
  const theirs = () => latest.current[now().id] ?? NOTHING;
  function put(next: Partial<Theirs>) {
    latest.current = { ...latest.current, [now().id]: { ...theirs(), ...next } };
    draw(latest.current);
  }
  // The window closes with its job.
  useEffect(() => () => {
    const left = latest.current[job.id];
    if (left) latest.current = { ...latest.current, [job.id]: { ...left, shown: null, queue: [] } };
  }, [job.id]);
  const turns = useRef(0);
  const reading = useRef(false);

  const unit_mm = unit === 'in' ? MM_PER_INCH : 1;
  const usedAs = (name: string) => now().lists.find((l) => l.name === name);
  const without = (name: string) => { const { [name]: _, ...rest } = theirs().drafts; return rest; };
  /** A list as it was left; one that is not there yet is empty. */
  function find(name: string): Draft {
    const draft = theirs().drafts[name];
    const used = usedAs(name);
    // After Undo it can be another than the one that was used last.
    if (used && (!draft || draft.state === 'used')) return { list: used, book: draft?.list.text === used.text ? draft.book : null, state: 'used' };
    return draft ?? { list: { name, text: '', unit_mm }, book: null, state: 'typed' };
  }
  const known = () => [...new Set([...now().lists.map((l) => l.name), ...Object.keys(theirs().drafts)])].map(find);
  const current = () => { const { shown } = theirs(); return shown && find(shown.name); };

  const failed = (file: string, e: unknown) => fail(file, e instanceof Error ? e.message : String(e));
  const decode = async (file: string, bytes: Uint8Array, sheet?: string): Promise<Book> => ({ ...await decodeList(file, bytes, sheet), file, bytes });
  function show(draft: Draft, turn = ++turns.current) {
    const { name } = draft.list;
    put({ drafts: { ...theirs().drafts, [name]: draft }, shown: { name, turn }, queue: theirs().queue.filter((q) => q !== name), gone: null });
  }
  /** The next list comes into the window, if there is one. */
  async function next(): Promise<void> {
    const [first, ...queue] = theirs().queue;
    if (!first || reading.current) return;
    put({ queue });
    if (typeof first === 'string') {
      const draft = known().find((d) => d.list.name === first);
      return draft ? show(draft) : next();
    }
    const here = stay();
    reading.current = true;
    const book = await first.arrayBuffer().then((bytes) => decode(first.name, new Uint8Array(bytes))).catch((e) => { if (here()) failed(first.name, e); });
    reading.current = false;
    if (!book || !here()) return next();
    // This is the next version of a file that was only looked at.
    put({ drafts: Object.fromEntries(Object.entries(theirs().drafts).filter(([, d]) => d.state !== 'opened' || d.book?.file !== book.file)) });
    show(listFor(book, known(), unit_mm));
  }
  /** These come into the window now. The list that is in it comes back after them, unless it is settled. */
  function ahead(...lists: (File | string)[]) {
    const there = current();
    const back = there && there.state !== 'used' && there.list.text.trim() && !lists.includes(there.list.name) ? [there.list.name] : [];
    put({ queue: [...lists, ...back, ...theirs().queue] });
    return next();
  }
  /** The window is done with its list, and these are the drafts that are left. */
  function leave(drafts: Record<string, Draft>, gone: Theirs['gone'] = null) {
    put({ drafts, gone, shown: null });
    void next();
  }

  const draft = current();
  const { shown, queue, gone, drafts } = theirs();
  /** Not part of the job as they are now. */
  const waiting = useMemo(() => Object.values(drafts).filter(({ list, state }) => list.text.trim() && (state === 'typed' || !usedAs(list.name))), [drafts, job.lists]);
  /** Those that would be lost with the page, also when Undo took them out of the job. A file that is only looked at can be opened again. */
  const typed = useMemo(() => waiting.filter((d) => d.state !== 'opened').map((d) => d.list), [waiting]);
  return {
    /** The list in the window, if it is open. */
    draft,
    typed,
    /** Typed lists of a job that is about to be opened. */
    bring: (id: string, lists: PartsList[]) => { latest.current = { ...latest.current, [id]: withTyped(lists) }; },
    /** Which window that is. */
    turn: shown?.turn,
    used: !!draft && !!usedAs(draft.list.name),
    /** The lists that come after it. */
    following: queue.map((q) => (typeof q === 'string' ? listTitle(q) : q.name)),
    waiting: waiting.map((d) => d.list.name),
    open: (name = TYPED) => { put({ drafts: { ...theirs().drafts, [name]: find(name) } }); return ahead(name); },
    openFiles: (files: File[]) => ahead(...files),
    /** Rows from the clipboard are a list of their own: they need not have the columns of another. Text without a part
     * in it is none, unless it is cells. */
    openText: async (rows: string) => {
      const text = `${rows}\n`;
      const same = known().find((d) => d.list.text === text);
      const name = same?.list.name ?? freeName(known().map((d) => d.list.name));
      if (!same) {
        const here = stay();
        const list = { name, text, unit_mm };
        const read = await readList(everyPart(now()), list).catch(() => null);
        if (!here() || !(read?.report.parts.length || hasCells(rows))) return;
        put({ drafts: { ...theirs().drafts, [name]: { list, book: null, state: 'opened' } } });
      }
      await ahead(name);
    },
    /** Open used lists again whose missing drawings are here now, after the one in the window. */
    recheck: async () => {
      const here = stay();
      for (const list of now().lists.filter((l) => l.unusable)) {
        const read = await readList(everyPart(now()), list).catch(() => null);
        if (!here()) return;
        const { shown, queue } = theirs();
        if (read && read.report.problems.length < list.unusable! && shown?.name !== list.name) put({ queue: [...queue, list.name] });
      }
      if (!theirs().shown) await next();
    },
    /** Another sheet of the workbook, in the same window. One that was changed is there again as it was left. */
    readSheet: async (sheet: string) => {
      const from = current()?.book;
      if (!from) return;
      const here = stay();
      const { shown } = theirs();
      const book = await decode(from.file, from.bytes, sheet).catch((e) => { if (here()) failed(from.file, e); });
      const before = here() && theirs().shown === shown && current();
      if (!book || !before) return;
      if (before.state === 'opened') put({ drafts: without(before.list.name) });
      show(listFor(book, known(), before.list.unit_mm), shown!.turn);
    },
    edit: (list: PartsList) => {
      const used = usedAs(list.name);
      const as = used?.text === list.text && used.unit_mm === list.unit_mm ? 'used' : 'typed';
      put({ drafts: { ...theirs().drafts, [list.name]: { ...find(list.name), list, state: as } }, gone: null });
    },
    /** `list` has a name of its own, or that of the list whose place it takes. */
    use: (list: PartsList, reading: ListReading, others?: boolean) => {
      const draft = current();
      if (!draft) return;
      change((j) => withList(j, list, reading, others));
      leave({ ...without(draft.list.name), [list.name]: { ...draft, list, state: 'used' } });
    },
    remove: () => {
      const draft = current();
      if (!draft) return;
      change((j) => withoutList(j, draft.list.name));
      leave(without(draft.list.name));
    },
    /** What was only looked at goes, but not while a search keeps it from being used. */
    close: () => {
      const draft = current();
      if (!draft) return;
      const { name } = draft.list;
      leave(draft.state !== 'opened' ? theirs().drafts : busyNow.current ? { ...theirs().drafts, [name]: { ...draft, state: 'typed' } } : without(name));
    },
    /** Throws away a list that is not used, or what was changed in one that is. */
    discard: (name: string) => {
      const draft = find(name);
      const used = usedAs(name);
      const rest = used ? { ...without(name), [name]: { ...draft, list: used, state: 'used' as const } } : without(name);
      const gone = { draft, from: now() };
      if (theirs().shown?.name === name) leave(rest, gone);
      else put({ drafts: rest, gone });
    },
    /** The list that was discarded just now. */
    discarded: gone?.from === job ? gone.draft.list.name : null,
    bringBack: () => { const { gone } = theirs(); if (gone) put({ drafts: { ...theirs().drafts, [gone.draft.list.name]: gone.draft }, gone: null }); },
  };
}
export type Lists = ReturnType<typeof useLists>;
