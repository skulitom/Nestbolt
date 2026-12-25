import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { Draft } from './drafts';
import { readList } from './engine';
import { partSize } from './fit';
import { plainReason } from './import-failures';
import { listName, listTitle, TYPED } from './parts-list';
import type { ListReading } from './parts-list';
import type { Library, LibraryPart, PartsList } from './types';
import { sizeText } from './units';
import type { Unit } from './units';
import { messageOf } from './use-app';
import type { AppState } from './use-app';
import type { Drawings } from './use-drawings';
import type { Lists } from './use-lists';

const EXAMPLE = 'Shelf 600x300 x4\nDoor 396x716 x2\nØ50 x8';
const LIST_UNITS = [[1, 'mm'], [10, 'cm'], [25.4, 'in']] as const;
/** More rows than this are read, but not all shown. */
const SHOWN = 300;

const count = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString('en')} ${n === 1 ? one : many}`;
const some = (names: string[], most = 4) => names.slice(0, most).join(', ') + (names.length > most ? ` and ${names.length - most} more` : '');

const sizeOf = (part: LibraryPart | undefined, unit: Unit) => (part ? sizeText(...partSize(part), unit) : '');

/** The second press of a double click is not for the window, or the page, that is under the pointer by then: the rest of
 * the presses that the browser counts together goes nowhere. */
function onlyOnce() {
  const kinds = ['mousedown', 'click'] as const;
  const rest = (event: MouseEvent) => {
    if (event.detail > 1) { event.preventDefault(); event.stopPropagation(); } else for (const kind of kinds) removeEventListener(kind, rest, true);
  };
  for (const kind of kinds) addEventListener(kind, rest, true);
}

/** How a list was read, and which one. */
interface Read { list: PartsList; drawings: Library | null; reading: ListReading | null; error: string | null }

/** Type sizes, paste cells or open a spreadsheet, and see how it is read before the parts change. */
export function ListDialog({ app, lists, draft, imports, drawings }: { app: AppState; lists: Lists; draft: Draft; imports: Drawings;
  /** The drawings that its rows can name. */
  drawings: Library | null;
}) {
  const { job, unit, busy, nameOf } = app;
  const { failures, sets } = job;
  const { list, book, state } = draft;
  const dialog = useRef<HTMLDialogElement>(null);
  const box = useRef<HTMLTextAreaElement>(null);
  // Before the browser draws again: a key that is typed until then would be lost.
  useLayoutEffect(() => {
    const shown = dialog.current!;
    const from = document.activeElement;
    shown.showModal();
    // The browser can close it by itself too, such as for a second Escape.
    shown.addEventListener('close', lists.close);
    return () => {
      shown.removeEventListener('close', lists.close);
      // Closed before it is removed, it gives the focus back to the button that opened it. That can be gone with what was done here.
      shown.close();
      queueMicrotask(() => { if (from && !from.isConnected) document.getElementById('type-sizes')?.focus({ preventScroll: true }); });
      onlyOnce();
    };
  }, []);
  useLayoutEffect(() => {
    // A file is read from its top; typing goes on at the end.
    const at = book ? 0 : list.text.length;
    box.current?.setSelectionRange(at, at);
    if (book) box.current?.scrollTo(0, 0);
  }, [book?.sheet]);

  const { used } = lists;
  /** Lists of the project whose files have the name of this one's. */
  const before = used ? [] : (draft.like ?? []).filter((name) => job.lists.some((l) => l.name === name));
  /** As it is called if it takes the place of the one before. */
  const as = before.length ? { ...list, name: before[0] } : list;
  const [read, setRead] = useState<Read | null>(null);
  /** Whether the drawings that no row names are cut too, once somebody has said so. */
  const [others, setOthers] = useState<boolean>();
  const empty = !list.text.trim();
  const isFor = ({ list: of, drawings: with_ }: Read, wanted: PartsList) => (
    of.name === wanted.name && of.text === wanted.text && of.unit_mm === wanted.unit_mm && with_ === drawings);
  /** What is shown was read from another text than the one in the box, or beside other drawings. */
  const old = !read || !isFor(read, as);
  const look = (list: PartsList): Promise<Read> => readList(drawings, list).then((reading) => ({ list, drawings, reading, error: null }),
    (e) => ({ list, drawings, reading: null, error: messageOf(e) }));
  useEffect(() => {
    let current = true;
    const timer = setTimeout(async () => {
      const next = empty ? null : await look(as);
      if (current) setRead(next);
    }, read ? 250 : 0);
    return () => { current = false; clearTimeout(timer); };
  }, [as.name, list, drawings]);

  const report = empty ? undefined : read?.reading?.report;
  const parts = report?.parts.filter((p) => !report.beside.includes(p.id)) ?? [];
  const pieces = parts.reduce((n, p) => n + p.quantity, 0);
  const byId = new Map([...(drawings?.parts ?? []), ...(read?.reading?.library.parts ?? [])].map((p) => [p.id, p]));
  const groups = report?.boards.length ? report.boards : [{ label: '', parts }];
  const grain = parts.some((p) => p.grain);
  const columns = grain ? 4 : 3;
  const missing = report?.problems.some((p) => p.reason.startsWith('no part is called'));

  const going = useRef(false);
  /** Under its own name, or in place of the list that has this one. */
  async function use(name: string) {
    if (going.current) return;
    going.current = true;
    const wanted = { ...list, name };
    const latest = read && isFor(read, wanted) ? read : await look(wanted);
    // Closed meanwhile.
    if (!dialog.current) return;
    if (latest.reading?.report.parts.length) lists.use(wanted, latest.reading, others);
    else { setRead(latest); going.current = false; }
  }
  const off = !!busy || empty || !read || (!old && !parts.length);

  return (
    <dialog ref={dialog} class="list-dialog" aria-labelledby="list-title" onCancel={(e) => { e.preventDefault(); lists.close(); }}>
      <div class="section-head">
        <h2 id="list-title">{list.name === TYPED ? 'Parts by size, or from a list'
          : `Parts list: ${listTitle(before.length && book ? listName(book.file, book.sheet, book.sheets) : list.name)}`}</h2>
        <button type="button" class="icon" aria-label="Close" onClick={lists.close}>×</button>
      </div>
      <div class="list-columns">
        <div class="list-text">
          <textarea ref={box} aria-label="The parts, one on each line" spellcheck={false} autofocus rows={12} placeholder={EXAMPLE} value={list.text}
            onInput={(e) => lists.edit({ ...list, text: e.currentTarget.value })} />
          <p class="hint">One part on each line: a name, a size and how many. Or paste cells from a spreadsheet. A line with the name of an imported drawing sets how many of it to cut.</p>
          <div class="list-options">
            <label>Sizes without a unit are in <select aria-label="Unit of sizes without one" value={list.unit_mm} onChange={(e) => lists.edit({ ...list, unit_mm: Number(e.currentTarget.value) })}>
              {LIST_UNITS.map(([mm, name]) => <option key={name} value={mm}>{name}</option>)}</select></label>
            {book && book.sheets.length > 1 ? <label>Sheet <select aria-label="Sheet of the workbook" value={book.sheet ?? ''} onChange={(e) => lists.readSheet(e.currentTarget.value)}>
              {book.sheets.map((s) => <option key={s}>{s}</option>)}</select></label> : null}
            <label class="open-file">Open CSV, Excel or LibreOffice…
              <input type="file" accept=".csv,.tsv,.txt,.xlsx,.xlsm,.xls,.ods" onClick={(e) => { e.currentTarget.value = ''; }} onChange={(e) => imports.onFiles(e.currentTarget.files)} /></label>
          </div>
        </div>
        <div class="list-read" aria-live="polite" aria-busy={old && !empty}>
          {imports.refused ? <p class="error" role="alert">{imports.refused}</p> : null}
          {failures.map((f) => <p key={f.file} class="error" role="alert"><strong>{f.file} was not opened.</strong> {plainReason(f, unit)}</p>)}
          {empty ? <p class="hint">What is read from the list shows here.</p> : null}
          {read?.error && !empty ? <p class="error">{read.error}</p> : null}
          {report ? <>
            <p><strong>{count(parts.length, 'part')}, {count(pieces, 'piece')}</strong>{sets > 1 ? `, for each of ${sets} sets` : ''}{parts.length ? '' : ': no row could be used'}.
              {report.boards.length ? ` ${report.boards.length} materials, each with a tab and sheets of its own.` : ''}</p>
            {report.problems.length ? <div class="list-problems" role="alert">
              <p>{count(report.problems.length, 'row')} could not be used, so {report.problems.length === 1 ? 'its part' : 'their parts'} would be missing:</p>
              <ul>{report.problems.slice(0, 20).map((p) => <li key={p.line}>Line {p.line} ({p.row}): {p.reason}</li>)}</ul>
              {report.problems.length > 20 ? <p>And {report.problems.length - 20} more.</p> : null}
              {missing ? <p>Drop the drawings of these parts here too, or give the rows a size.</p> : null}
            </div> : null}
            {parts.length ? <div class="list-parts"><table><thead><tr><th>Part</th><th>Size</th>{grain ? <th>Grain along</th> : null}<th>Pieces</th></tr></thead>
              {groups.map((g) => <tbody key={g.label}>
                {report.boards.length ? <tr class="material"><th colSpan={columns} scope="rowgroup">{g.label || 'No material'}</th></tr> : null}
                {g.parts.slice(0, SHOWN).map((p) => <tr key={p.id}><td>{nameOf(p.id)}</td><td>{sizeOf(byId.get(p.id), unit)}</td>{grain ? <td>{p.grain ? `its ${p.grain}` : 'any'}</td> : null}<td>{p.quantity}</td></tr>)}
                {g.parts.length > SHOWN ? <tr><td colSpan={columns}>And {g.parts.length - SHOWN} more.</td></tr> : null}
              </tbody>)}</table></div> : null}
            {report.unlisted.length && parts.length ? <label class="check"><input type="checkbox" checked={!!others} onChange={(e) => setOthers(e.currentTarget.checked)} />
              <span>Also cut {report.unlisted.length === 1 ? 'the drawing' : `the ${report.unlisted.length} drawings`} that the list does not name: {some(report.unlisted.map(nameOf))}</span></label> : null}
            <ul class="hint list-notes">
              <li>Read as {report.columns}.</li>
              {[...(book?.notes ?? []), ...report.notes].map((n) => <li key={n}>{n[0].toUpperCase() + n.slice(1)}.</li>)}
              {report.beside.length ? <li>The {report.beside.length === 1 ? 'imported drawing stays as it is' : `${report.beside.length} imported drawings stay as they are`}.</li> : null}
            </ul>
          </> : null}
        </div>
      </div>
      <div class="list-actions">
        {before.length ? <div class="list-again" role="group" aria-label="Lists with the same name">
          <p>{before.length === 1 ? `A list called ${before[0]} is` : `Lists called ${before.join(' and ')} are`} in the project already, with other rows.</p>
          {before.map((name) => <button key={name} type="button" disabled={off} onClick={() => use(name)}>Use it instead of {before.length === 1 ? 'the one before' : name}</button>)}
          <button type="button" disabled={off} onClick={() => use(list.name)}>Add it as another list</button>
          <small class="hint">Another list is called {list.name}.</small>
        </div> : <button type="button" class="primary" disabled={off} onClick={() => use(list.name)}>{used ? 'Update the parts' : 'Use these parts'}</button>}
        <button type="button" onClick={lists.close}>{state === 'opened' && !busy ? 'Cancel' : 'Close'}</button>
        {state === 'typed' && !empty ? <button type="button" class="link" onClick={() => lists.discard(list.name)}>{used ? 'Discard the changes' : 'Discard'}</button> : null}
        {used ? <button type="button" class="link" disabled={!!busy} onClick={lists.remove}>Take this list and its parts out</button> : null}
        {busy ? <span class="hint">{busy === 'Nesting…' ? 'The nest is still running. The list can be used when it is done, and stays here until then.' : busy}</span>
          : lists.following.length ? <span class="hint">{some(lists.following, 2)} {lists.following.length === 1 ? 'comes' : 'come'} next.</span> : null}
      </div>
    </dialog>
  );
}
