import { useEffect, useMemo, useRef, useState } from 'preact/hooks';
import { decodeList, readList } from './engine';
import type { Job } from './job';
import type { Book } from './list-dialog';
import { everyPart, freeName, listName, TYPED, withList, withoutList } from './parts-list';
import type { ListReading } from './parts-list';
import type { PartsList } from './types';
import { MM_PER_INCH } from './units';
import type { Unit } from './units';

/** A list as it was last seen in the window: opened from a file, typed or changed there, or used as it is. */
interface Draft { list: PartsList; book: Book | null; state: 'opened' | 'typed' | 'used' }

const typedDrafts = (typed: PartsList[]): Record<string, Draft> => Object.fromEntries(typed.map((list) => [list.name, { list, book: null, state: 'typed' }]));

/** The list window: which list is in it, and the lists that are not part of the job as they are. What is typed stays
 * with its job; a file that was only looked at can be opened again. */
export function useLists(app: { job: Job; now: () => Job; change: (to: (job: Job) => Job) => void; unit: Unit;
  fail: (file: string, message: string) => void;
  /** Typed lists that the first job comes with. */
  typed?: PartsList[] }) {
  const { job, now, change, unit, fail } = app;
  const [open, setOpen] = useState<string | null>(null);
  const [drafts, setDrafts] = useState<Record<string, Draft>>(() => typedDrafts(app.typed ?? []));
  /** Those of the other jobs of this page, by the id of the job. */
  const elsewhere = useRef(new Map<string, Record<string, Draft>>());
  const whose = useRef(job.id);
  /** Lists that were dropped together are looked at one after the other. */
  const queue = useRef<File[]>([]);
  useEffect(() => {
    if (whose.current === job.id) return;
    elsewhere.current.set(whose.current, drafts);
    whose.current = job.id;
    setOpen(null); setDrafts(elsewhere.current.get(job.id) ?? {}); queue.current = [];
  }, [job.id]);
  /** Typed or changed there, and not used since: what would be lost with the page. */
  const typed = useMemo(() => Object.values(drafts).filter((d) => d.state === 'typed' && d.list.text.trim()).map((d) => d.list), [drafts]);

  const isUsed = (name: string) => now().lists.some((l) => l.name === name);
  const of = (name: string): Draft => {
    const draft = drafts[name];
    const used = now().lists.find((l) => l.name === name);
    if (used && (!draft || draft.state === 'used')) return { list: used, book: draft?.book ?? null, state: 'used' };
    return draft ?? { list: { name, text: '', unit_mm: unit === 'in' ? MM_PER_INCH : 1 }, book: null, state: 'typed' };
  };
  const put = (draft: Draft) => setDrafts((all) => ({ ...all, [draft.list.name]: draft }));
  const forget = (name: string) => setDrafts(({ [name]: _, ...rest }) => rest);
  function show(draft: Draft) { put(draft); setOpen(draft.list.name); }

  async function read(file: string, bytes: Uint8Array, sheet?: string) {
    const text = await decodeList(file, bytes, sheet);
    const name = listName(file, text.sheet, text.sheets);
    show({ list: { ...of(name).list, name, text: text.text }, state: 'opened',
      book: { file, bytes, sheet: text.sheet, sheets: text.sheets, notes: text.notes } });
  }
  const failed = (file: string, e: unknown) => fail(file, e instanceof Error ? e.message : String(e));
  async function next() {
    const file = queue.current.shift();
    if (!file) { setOpen(null); return; }
    try {
      await read(file.name, new Uint8Array(await file.arrayBuffer()));
    } catch (e) {
      failed(file.name, e);
      await next();
    }
  }
  const draft = open === null ? null : of(open);
  return {
    /** The list in the window, if it is open. */
    draft,
    typed,
    /** Typed lists of a job that is about to be opened. */
    bring: (id: string, lists: PartsList[]) => { elsewhere.current.set(id, typedDrafts(lists)); },
    used: !!draft && isUsed(draft.list.name),
    /** Typed or changed, but not part of the job as they are now. */
    waiting: Object.values(drafts).filter(({ list, state }) => list.text.trim() && (state === 'typed' || !isUsed(list.name))).map((d) => d.list.name),
    open: (name = TYPED) => show(of(name)),
    openFiles: (files: File[]) => { queue.current.push(...files); return next(); },
    /** Rows from the clipboard are a list of their own: they need not have the columns of another. Text without a part
     * in it is none, unless it is cells. */
    openText: async (text: string) => {
      const name = freeName([...now().lists.map((l) => l.name), ...Object.keys(drafts)]);
      const list = { ...of(name).list, text: `${text}\n` };
      const reading = await readList(everyPart(now()), list).catch(() => null);
      if (reading?.report.parts.length || text.includes('\t')) show({ list, book: null, state: 'typed' });
    },
    /** Open a used list again whose missing drawings are here now. */
    recheck: async () => {
      for (const list of now().lists.filter((l) => l.unusable)) {
        const reading = await readList(everyPart(now()), list).catch(() => null);
        if (reading && reading.report.problems.length < list.unusable!) { show(of(list.name)); return; }
      }
    },
    readSheet: (sheet: string) => {
      const book = draft?.book;
      if (!book) return;
      if (draft.state === 'opened') forget(draft.list.name);
      read(book.file, book.bytes, sheet).catch((e) => failed(book.file, e));
    },
    edit: (list: PartsList) => put({ list, book: draft?.book ?? null, state: 'typed' }),
    use: (reading: ListReading, others: boolean) => {
      if (!draft) return;
      change((j) => withList(j, draft.list, reading, others));
      put({ ...draft, state: 'used' });
      void next();
    },
    remove: () => {
      if (!draft) return;
      change((j) => withoutList(j, draft.list.name));
      forget(draft.list.name);
      void next();
    },
    close: () => {
      if (draft?.state === 'opened') forget(draft.list.name);
      void next();
    },
  };
}
export type Lists = ReturnType<typeof useLists>;
