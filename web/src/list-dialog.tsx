import { useEffect, useRef, useState } from 'preact/hooks';
import { readList } from './engine';
import { partSize } from './fit';
import { plainReason } from './import-failures';
import type { ImportFailure } from './import-failures';
import { listTitle, TYPED } from './parts-list';
import type { ListReading } from './parts-list';
import type { Library, LibraryPart, PartsList } from './types';
import { sizeText } from './units';
import type { Unit } from './units';

/** The workbook that a list was read from, while it is at hand: it may have another sheet to read. */
export interface Book { file: string; bytes: Uint8Array; sheet: string | null; sheets: string[]; notes: string[] }

const EXAMPLE = 'Shelf 600x300 x4\nDoor 396x716 x2\nØ50 x8';
const LIST_UNITS = [[1, 'mm'], [10, 'cm'], [25.4, 'in']] as const;
/** More rows than this are read, but not all shown. */
const SHOWN = 300;

const count = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString('en')} ${n === 1 ? one : many}`;
const some = (names: string[], most = 4) => names.slice(0, most).join(', ') + (names.length > most ? ` and ${names.length - most} more` : '');

const sizeOf = (part: LibraryPart | undefined, unit: Unit) => (part ? sizeText(...partSize(part), unit) : '');

/** How a list was read, and which one. */
interface Read { list: PartsList; drawings: Library | null; reading: ListReading | null; error: string | null }

/** Type sizes, paste cells or open a spreadsheet, and see how it is read before the parts change. */
export function ListDialog(props: {
  list: PartsList; book: Book | null;
  /** The drawings that its rows can name. */
  drawings: Library | null;
  /** Files that were dropped on the window and could not be opened: the page that says so is behind it. */
  failures: ImportFailure[];
  sets: number; unit: Unit; busy: boolean;
  /** Its parts are in the job. */
  used: boolean;
  label: (id: string) => string;
  onChange: (list: PartsList) => void;
  onSheet: (sheet: string) => void;
  onFiles: (files: FileList | null) => void;
  onUse: (reading: ListReading, others: boolean) => void;
  onRemove: () => void;
  onClose: () => void;
}) {
  const { list, book, drawings, failures, sets, unit, busy, used, label, onChange, onSheet, onFiles, onUse, onRemove, onClose } = props;
  const dialog = useRef<HTMLDialogElement>(null);
  const box = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    dialog.current?.showModal();
    // A file is read from its top; typing goes on at the end.
    const at = book ? 0 : list.text.length;
    box.current?.setSelectionRange(at, at);
    if (book) box.current?.scrollTo(0, 0);
  }, [book?.sheet]);
  const [read, setRead] = useState<Read | null>(null);
  const [others, setOthers] = useState(false);
  const empty = !list.text.trim();
  /** What is shown was read from another text than the one in the box, or beside other drawings. */
  const old = !read || read.list !== list || read.drawings !== drawings;
  const look = (): Promise<Read> => readList(drawings, list).then((reading) => ({ list, drawings, reading, error: null }),
    (e) => ({ list, drawings, reading: null, error: e instanceof Error ? e.message : String(e) }));
  useEffect(() => {
    let current = true;
    const timer = setTimeout(async () => {
      const next = empty ? null : await look();
      if (current) setRead(next);
    }, read ? 250 : 0);
    return () => { current = false; clearTimeout(timer); };
  }, [list, drawings]);

  const report = empty ? undefined : read?.reading?.report;
  const parts = report?.parts.filter((p) => !report.beside.includes(p.id)) ?? [];
  const pieces = parts.reduce((n, p) => n + p.quantity, 0);
  const byId = new Map([...(drawings?.parts ?? []), ...(read?.reading?.library.parts ?? [])].map((p) => [p.id, p]));
  const groups = report?.boards.length ? report.boards : [{ label: '', parts }];
  const grain = parts.some((p) => p.grain);
  const columns = grain ? 4 : 3;
  const missing = report?.problems.some((p) => p.reason.startsWith('no part is called'));

  async function use() {
    const latest = old ? await look() : read;
    setRead(latest);
    if (latest.reading?.report.parts.length) onUse(latest.reading, others);
  }

  return (
    <dialog ref={dialog} class="list-dialog" aria-labelledby="list-title" onCancel={(e) => { e.preventDefault(); onClose(); }}>
      <div class="section-head">
        <h2 id="list-title">{list.name === TYPED ? 'Parts by size, or from a list' : `Parts list: ${listTitle(list.name)}`}</h2>
        <button type="button" class="icon" aria-label="Close" onClick={onClose}>×</button>
      </div>
      <div class="list-columns">
        <div class="list-text">
          <textarea ref={box} aria-label="The parts, one on each line" spellcheck={false} autofocus rows={12} placeholder={EXAMPLE} value={list.text}
            onInput={(e) => onChange({ ...list, text: e.currentTarget.value })} />
          <p class="hint">One part on each line: a name, a size and how many. Or paste cells from a spreadsheet. A line with the name of an imported drawing sets how many of it to cut.</p>
          <div class="list-options">
            <label>Sizes without a unit are in <select aria-label="Unit of sizes without one" value={list.unit_mm} onChange={(e) => onChange({ ...list, unit_mm: Number(e.currentTarget.value) })}>
              {LIST_UNITS.map(([mm, name]) => <option key={name} value={mm}>{name}</option>)}</select></label>
            {book && book.sheets.length > 1 ? <label>Sheet <select aria-label="Sheet of the workbook" value={book.sheet ?? ''} onChange={(e) => onSheet(e.currentTarget.value)}>
              {book.sheets.map((s) => <option key={s}>{s}</option>)}</select></label> : null}
            <label class="open-file">Open CSV, Excel or LibreOffice…
              <input type="file" accept=".csv,.tsv,.txt,.xlsx,.xlsm,.xls,.ods" onClick={(e) => { e.currentTarget.value = ''; }} onChange={(e) => onFiles(e.currentTarget.files)} /></label>
          </div>
        </div>
        <div class="list-read" aria-live="polite" aria-busy={old && !empty}>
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
                {g.parts.slice(0, SHOWN).map((p) => <tr key={p.id}><td>{label(p.id)}</td><td>{sizeOf(byId.get(p.id), unit)}</td>{grain ? <td>{p.grain ? `its ${p.grain}` : 'any'}</td> : null}<td>{p.quantity}</td></tr>)}
                {g.parts.length > SHOWN ? <tr><td colSpan={columns}>And {g.parts.length - SHOWN} more.</td></tr> : null}
              </tbody>)}</table></div> : null}
            {report.unlisted.length && parts.length ? <label class="check"><input type="checkbox" checked={others} onChange={(e) => setOthers(e.currentTarget.checked)} />
              <span>Also cut {report.unlisted.length === 1 ? 'the drawing' : `the ${report.unlisted.length} drawings`} that the list does not name: {some(report.unlisted.map(label))}</span></label> : null}
            <ul class="hint list-notes">
              <li>Read as {report.columns}.</li>
              {[...(book?.notes ?? []), ...report.notes].map((n) => <li key={n}>{n[0].toUpperCase() + n.slice(1)}.</li>)}
              {report.beside.length ? <li>The {report.beside.length === 1 ? 'imported drawing stays as it is' : `${report.beside.length} imported drawings stay as they are`}.</li> : null}
            </ul>
          </> : null}
        </div>
      </div>
      <div class="list-actions">
        <button type="button" class="primary" disabled={busy || empty || (!old && !parts.length)} onClick={use}>{used ? 'Update the parts' : 'Use these parts'}</button>
        <button type="button" onClick={onClose}>{used ? 'Close' : 'Cancel'}</button>
        {used ? <button type="button" class="link" disabled={busy} onClick={onRemove}>Take this list and its parts out</button> : null}
      </div>
    </dialog>
  );
}
