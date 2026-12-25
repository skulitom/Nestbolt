import { useEffect, useRef, useState } from 'preact/hooks';
import { download } from './download';
import { newId } from './job';
import { UNTITLED } from './export-names';
import { layoutOf, leftOf } from './sheet-rest';
import { piecesOf, withSheet } from './sheet-sizes';
import { leftoversIn, noteTaken, putOnShelf, readShelf, shelfFile, stillThere, takeOffShelf, together, watchShelf } from './shelf';
import type { Leftover } from './shelf';
import type { OffcutMode, RequestSheet } from './types';
import type { AppState } from './use-app';

/** What a leftover is called in a sentence. */
export const nameOnShelf = ({ sheet }: Leftover) => sheet.name?.trim() || 'Leftover without a name';

/** The shelf of leftovers, and what the job on screen takes from it and puts there. */
export function useShelf(app: AppState) {
  const { job, now, change, learn, stay, say, guarded, opened } = app;
  /** With those that are used up; null until they are read. */
  const [all, setAll] = useState<Leftover[] | null>(null);
  const read = async () => setAll(await readShelf());
  useEffect(() => {
    // A browser that stores nothing has an empty shelf.
    void read().catch(() => setAll([]));
    return watchShelf(() => void read());
  }, []);

  /** How many sheets of each leftover were marked as cut when this last looked. A job that was just opened has no such mark. */
  const marked = useRef(new Map<string, number>());
  // A leftover whose sheet is marked as cut is off the shelf. It is back when the mark goes, by hand or with Undo.
  useEffect(() => {
    for (const [id, { leftover, take }] of Object.entries(job.origins)) {
      const one = take && all?.find((l) => l.id === leftover);
      if (!one) continue;
      const cut = layoutOf(job)?.sheets.filter((s) => s.stock_id === id && job.cut.has(s.id)) ?? [];
      const before = marked.current.get(`${opened} ${take}`);
      marked.current.set(`${opened} ${take}`, cut.length);
      if (cut.length === before || (before === undefined && cut.length <= (one.taken?.[take] ?? 0))) continue;
      void noteTaken(one.id, take, cut.length).then(read, () => {});
      const last = cut[cut.length - 1]?.id;
      if (before !== undefined && cut.length > before) {
        say({ look: 'question', text: `“${nameOnShelf(one)}” is cut, so it left the shelf. What is left of it?`, ways: [
          { label: 'Keep its exact shape', go: guarded(() => keepRest(last, 'exact', take)) },
          { label: 'Keep the straight piece above the parts', go: guarded(() => keepRest(last, 'rectangular', take)) },
          { label: 'Nothing to keep', go: () => say(null) }] });
      }
    }
  }, [all, opened, job.cut, job.result, job.kept, job.origins]);

  async function keepAll(leftovers: Leftover[]) {
    try { await putOnShelf(leftovers); } catch { throw new Error('This browser cannot keep it: its storage is full or switched off.'); }
    await read();
  }
  /** Puts a sheet on the shelf as it is, and says so. */
  async function keep({ id: _, from_import: __, ...sheet }: RequestSheet, { from, after, taken }: Pick<Leftover, 'from' | 'after' | 'taken'>): Promise<Leftover> {
    const one: Leftover = { id: newId(), date: new Date().toISOString(), ...(from ? { from } : {}), ...(after ? { after } : {}), ...(taken ? { taken } : {}), sheet: { ...sheet, count: sheet.count ?? 1 } };
    await keepAll([one]);
    say({ text: `“${nameOnShelf(one)}” is on the shelf of leftovers now.`, ways: [{ label: 'Take it off again', go: guarded(async () => { await takeOffShelf(one.id); await read(); say(null); }) }] });
    return one;
  }

  /** Keeps those of a sheet size that are not cut yet, as they are. The job has it then as if it came from the shelf: cut here, it is gone there. */
  async function keepSize(sheet: RequestSheet) {
    const [id, take] = [sheet.id!, newId()];
    const { sheets: cut } = piecesOf(now(), id);
    const { id: leftover } = await keep({ ...sheet, count: sheet.count ?? cut + 1 }, { from: now().origins[id]?.from, ...(cut ? { taken: { [take]: cut } } : {}) });
    learn((j) => (j.request.sheets.includes(sheet) ? { ...j, origins: { ...j.origins, [id]: { ...j.origins[id], leftover, take } } } : j));
  }

  /** Keeps what is left of a sheet of the layout, when its pieces are cut out. */
  async function keepRest(sheet: string, mode: OffcutMode, after?: string) {
    const here = stay();
    const { remnants: [{ width_mm, height_mm, area_mm2, outline_mm }], of, number } = await leftOf(app, sheet, mode);
    if (!here()) return;
    const job = now().name.trim() === UNTITLED ? '' : now().name.trim();
    const [sheetName, one] = [of.name?.trim().replace(/^Rest of /, ''), of.count === 1];
    const name = job ? `${job}, sheet ${number}` : sheetName ? `Rest of ${sheetName}${one ? '' : `, sheet ${number}`}` : `Rest of sheet ${number}`;
    // A rectangle needs no outline, and is no larger than a person measures.
    const plain = !outline_mm.some((p) => p.holes.length) && area_mm2 > width_mm * height_mm * (1 - 1e-6);
    await keep({ name, margins_mm: of.margins_mm, defects_mm: [], count: 1, use_first: true,
      ...(plain ? { width_mm: Math.floor(width_mm + 1e-6), height_mm: Math.floor(height_mm + 1e-6) } : { width_mm, height_mm, outline_mm, outline_tolerance_mm: of.outline_tolerance_mm }) },
    { from: job, after });
  }

  async function remove(one: Leftover) {
    await takeOffShelf(one.id);
    await read();
    say({ text: `“${nameOnShelf(one)}” is off the shelf.`, ways: [{ label: 'Put it back', go: guarded(async () => { await keepAll([one]); say(null); }) }] });
  }

  const there = (all ?? []).filter((l) => stillThere(l) > 0);
  /** Those that the job on screen has taken, on any of its boards. */
  const inJob = new Set([job, ...job.boards].flatMap((b) => Object.values(b.origins).map((o) => o.leftover)));
  const take = (one: Leftover) => change((j) => withSheet(j, { ...one.sheet, count: stillThere(one) },
    { origin: { ...(one.from ? { from: one.from } : {}), leftover: one.id, take: newId() } }));

  const save = () => download('leftovers.json', shelfFile(there), 'application/json');
  async function open(file: File) {
    const { leftovers, unread } = leftoversIn(await file.text());
    await keepAll(together(all ?? [], leftovers));
    const n = leftovers.length;
    say({ text: `${n === 1 ? 'One leftover' : `${n} leftovers`} from ${file.name} ${n === 1 ? 'is' : 'are'} on the shelf now.${unread ? ` ${unread} more could not be read.` : ''}` });
  }

  return { there, inJob, take, keepSize, keepRest: (sheet: string, mode: OffcutMode) => keepRest(sheet, mode), remove, save, open };
}
export type Shelf = ReturnType<typeof useShelf>;
