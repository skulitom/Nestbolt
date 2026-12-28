import { useRef, useState } from 'preact/hooks';
import { ShopDialog } from './order-dialog';
import type { Library } from './types';

/** A directory picker also returns every subdirectory. An old revision in a backup folder
 * must never replace a drawing in the folder the operator picked. Only inspect names here. */
function inFolder(files: File[]) {
  const drawings: File[] = [], orders: File[] = [];
  let nested = 0;
  for (const file of files) {
    const path = file.webkitRelativePath.split('/');
    if (path.length !== 2 || !path[0] || path[1] !== file.name) { nested++; continue; }
    if (file.name.startsWith('._')) continue; // Finder metadata on removable drives
    if (/\.dxf$/i.test(file.name)) drawings.push(file);
    if (/\.(csv|tsv)$/i.test(file.name)) orders.push(file);
  }
  const compare = new Intl.Collator('en', { numeric: true });
  const byName = (a: File, b: File) => compare.compare(a.name, b.name);
  return { folder: files[0].webkitRelativePath.split('/')[0], nested,
    drawings: drawings.sort(byName), orders: orders.sort(byName) };
}

function ReviewFolder({ batch, library, pending, onClose, onImport }: {
  batch: ReturnType<typeof inFolder>; library: Library | null; pending: File | null;
  onClose: () => void; onImport: (files: File[]) => void;
}) {
  const { folder, drawings, orders, nested } = batch;
  const [omitted, setOmitted] = useState(new Set<File>());
  const [order, setOrder] = useState('');
  const existing = new Set(library?.imports?.map((i) => i.file));
  const selected = drawings.filter((f) => !omitted.has(f));
  const reopens = selected.filter((f) => existing.has(f.name)).length;
  const sheet = orders.find(f => f.name === order);
  const review = sheet ?? pending;
  const single = !pending && orders.length === 1 ? orders[0] : null;
  return <ShopDialog title="Open DXF folder" onClose={onClose}>
    <div class="shop-body folder-review">
      <p><strong>{folder}</strong> · {drawings.length ? `${drawings.length} DXF ${drawings.length === 1 ? 'file' : 'files'}` : 'No DXF files in this folder.'}
        <small>Only drawings directly in this folder are included. {nested > 0 ? 'Files in subfolders were skipped.' : ''}</small></p>
      {drawings.length ? <>
        {single ? <label class="folder-attach">
          <input type="checkbox" checked={!!sheet} onChange={e => setOrder(e.currentTarget.checked ? single.name : '')} />
          <span>Review quantities from <strong><bdi>{single.name}</bdi></strong>
            <small>Match the order to the drawings before applying it.</small>
          </span>
        </label> : orders.length ? <label class="folder-order">
          <span>Order to review<small>{orders.length === 1 ? '1 file' : `${orders.length} files`} in this folder</small></span>
          <select value={order} onChange={(event) => setOrder(event.currentTarget.value)}>
            <option value="">{pending ? `Keep pending order · ${pending.name}` : 'Drawings only'}</option>
            {orders.map(f => <option key={f.name} value={f.name}>{pending ? `From this folder · ${f.name}` : f.name}</option>)}
          </select>
        </label> : null}
        <div class="folder-choice">
          <strong>{selected.length} of {drawings.length} selected</strong>
          <button class="link" type="button" onClick={() => setOmitted(omitted.size ? new Set() : new Set(drawings))}>
            {omitted.size ? 'Select all' : 'Clear selection'}
          </button>
        </div>
        <div class="folder-files" role="group" aria-label="DXF files">
          {drawings.map((f) => <label key={f.name}>
            <input type="checkbox" checked={!omitted.has(f)} onChange={(event) => {
              const next = new Set(omitted);
              if (event.currentTarget.checked) next.delete(f); else next.add(f);
              setOmitted(next);
            }} />
            <span>{f.name}</span>{existing.has(f.name) ? <small>Reopen</small> : null}
          </label>)}
        </div>
        {reopens > 0 ? <p class="folder-reopen">Reopening {reopens} {reopens === 1 ? 'drawing' : 'drawings'} will replace previously imported parts. Check any locked or cut copies.</p> : null}
      </> : <p>Choose the folder containing the drawings, or use <strong>Choose files</strong> to select individual files.</p>}
    </div>
    <div class="shop-actions">
      <div aria-live="polite">{!drawings.length || (!orders.length && !pending) ? 'Files stay on this computer.'
        : review ? <>Next, review <strong title={review.name}><bdi>{review.name}</bdi></strong></>
        : 'Drawings only · No order selected'}</div>
      <button type="button" onClick={onClose}>Cancel</button>
      {drawings.length > 0 ? <button type="button" class="primary" disabled={!selected.length} onClick={() => {
        onImport(sheet ? [...selected, sheet] : selected);
      }}>Open {selected.length} {selected.length === 1 ? 'DXF' : 'DXFs'}</button> : null}
    </div>
  </ShopDialog>;
}

export function DrawingPicker({ dropping, busy, library, pending, onFiles }: {
  dropping: boolean; busy: boolean; library: Library | null; pending: File | null; onFiles: (files: File[]) => void;
}) {
  const input = useRef<HTMLInputElement>(null);
  const folder = useRef<HTMLInputElement>(null);
  const [batch, setBatch] = useState<ReturnType<typeof inFolder> | null>(null);
  const canPick = 'webkitdirectory' in HTMLInputElement.prototype && !library?.lightburn;
  return <>
    <div class={`drop${dropping ? ' dropping' : ''}`}>
      <input ref={input} hidden type="file" accept=".svg,.dxf,.lbrn,.lbrn2,.csv,.tsv" multiple onChange={(e) => {
        const files = [...e.currentTarget.files ?? []];
        e.currentTarget.value = '';
        onFiles(files);
      }} />
      <button type="button" disabled={busy} onClick={() => input.current?.click()}>Choose files</button>
      {canPick ? <button type="button" disabled={busy} onClick={() => {
        folder.current!.webkitdirectory = true;
        folder.current!.click();
      }}>Open DXF folder</button> : null}
      <span>Drop SVG, DXF or LightBurn files and an optional order CSV</span>
    </div>
    <input ref={folder} type="file" hidden multiple onChange={(e) => {
      const files = [...e.currentTarget.files ?? []];
      e.currentTarget.value = '';
      if (files.length) setBatch(inFolder(files));
    }} />
    {batch ? <ReviewFolder batch={batch} library={library} pending={pending} onClose={() => setBatch(null)}
      onImport={(files) => { setBatch(null); onFiles(files); }} /> : null}
  </>;
}
