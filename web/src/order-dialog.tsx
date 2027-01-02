import type { ComponentChildren } from 'preact';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { ORDER_LIMIT, readOrderFile } from './order-csv';
import { orderTemplate, previewOrder } from './order';
import type { Design, Match, OrderReview } from './order';
import type { OrderLine } from './types';
import './order.css';
import { NAME } from './language';

export function ShopDialog({ title, onClose, children }: { title: string; onClose: () => void; children: ComponentChildren }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const box = dialog.current!;
    box.showModal();
    return () => box.close();
  }, []);
  return <dialog class="shop-dialog" ref={dialog} aria-labelledby="shop-dialog-title" onCancel={onClose}>
    <div class="shop-title"><h2 id="shop-dialog-title">{title}</h2>
      <button type="button" aria-label="Close" onClick={onClose}>×</button>
    </div>
    {children}
  </dialog>;
}

function Drawing({ id, file, board }: { id: string; file: string; board?: string }) {
  return <><span {...NAME}>{file || id}</span><small {...NAME}>{board !== undefined ? board + ' · ' : ''}{id}</small></>;
}

function Matches({ matches, revision, onEdit }: { matches: Match[]; revision: boolean; onEdit: (line: number) => void }) {
  const [limit, setLimit] = useState(200);
  const [issuesOnly, setIssuesOnly] = useState(false);
  const [changesOnly, setChangesOnly] = useState(false);
  const issues = matches.filter((m) => m.problem);
  const changes = revision ? matches.filter((m) => m.changed) : [];
  const someChanged = changes.length > 0 && changes.length < matches.length;
  const rows = issues.length ? (issuesOnly ? issues : matches) : changesOnly && someChanged ? changes : matches;
  return <>
    {issues.length ? <label class="check">
      <input type="checkbox" checked={issuesOnly} onChange={() => setIssuesOnly(!issuesOnly)} />
      Show only rows to check ({issues.length})
    </label> : someChanged ? <label class="check">
      <input type="checkbox" checked={changesOnly} onChange={() => setChangesOnly(!changesOnly)} />
      Show only changes ({changes.length})
    </label> : null}
    <div class="order-table preview" tabIndex={0} role="region" aria-label="Order preview">
      <table><thead><tr><th>Row</th><th>Drawing</th><th>Current</th><th>Order</th><th>Cut</th><th>To cut</th><th>Match</th></tr></thead>
        <tbody>{rows.slice(0, limit).map(({ line, name, design: d, quantity, problem, previous, changed, replaced, entered }) =>
          <tr class={problem ? 'order-issue' : ''}>
            <td data-label="Row">{line ? <button type="button" class="link" aria-label={`Edit row ${line}`}
              onClick={() => onEdit(line)}>{line}</button> : '–'}</td>
            <td {...NAME}>{d ? <Drawing {...d} /> : (name || '–')}</td>
            <td data-label="Current">{d?.current ?? '–'}</td>
            <td data-label="Order" class={changed ? 'order-change' : ''}>{quantity ?? (entered ? entered.slice(0, 24) : '–')}</td>
            <td data-label="Cut">{d?.cut ?? '–'}</td>
            <td data-label="To cut">{d && quantity !== undefined && quantity >= d.cut ? quantity - d.cut : '–'}</td>
            <td>{problem || (replaced ? 'Drawing changed' : revision && !previous ? 'Added' : 'Matched')}
              {!problem && previous && previous !== quantity ? <small>Previously {previous}</small> : null}
              {d && d.held > d.cut ? <small>{d.held - d.cut} locked to cut</small> : null}</td>
          </tr>)}</tbody>
      </table>
      {limit < rows.length ? <button type="button" onClick={() => setLimit(limit + 200)}>Show more rows ({rows.length - limit} left)</button> : null}
    </div>
  </>;
}

/** The first few headers, each cut short. */
const short = (names: string[]) => names.slice(0, 8).map((n) => n.length > 24 ? n.slice(0, 23) + '…' : n).join(', ') + (names.length > 8 ? ', …' : '');

interface ImportProps {
  designs: Design[];
  previous?: OrderLine[];
  file?: File;
  onClose: () => void;
  onApply: (order: OrderLine[]) => void;
  template: (text: string) => void;
}

export function ImportOrder({ designs, previous, file, onClose, onApply, template }: ImportProps) {
  const revision = !!previous;
  const [text, setText] = useState('');
  const [failure, setFailure] = useState('');
  const [reading, setReading] = useState(!!file);
  const [confirmed, setConfirmed] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const editor = useRef<HTMLTextAreaElement>(null);
  const version = useRef(0);
  function edit(line: number) {
    const box = editor.current!;
    const content = box.value;
    let start = 0;
    for (let i = 1; i < line; i++) start = content.indexOf('\n', start) + 1;
    const end = content.indexOf('\n', start);
    box.focus();
    box.setSelectionRange(start, end === -1 ? content.length : end);
    box.scrollTop = (line - 1) * parseFloat(getComputedStyle(box).lineHeight) - box.clientHeight / 3;
  }
  function read(file: File) {
    const ticket = ++version.current;
    setReading(true); setFailure(''); setText('');
    readOrderFile(file).then((data) => {
      if (version.current !== ticket) return;
      if (!data.trim()) setFailure('This order is empty.');
      setText(data);
    }).catch((error) => {
      if (version.current === ticket) setFailure(error.message || 'Could not open this file.');
    }).finally(() => { if (version.current === ticket) setReading(false); });
  }
  useEffect(() => {
    if (file) read(file);
    return () => { version.current++; };
  }, [file]);
  const preview = useMemo(() => text.trim() ? previewOrder(text, designs, previous) : null, [text, designs, previous]);
  useLayoutEffect(() => setConfirmed(false), [preview]);
  const verify = preview?.order && preview.drawingsToCheck.length > 0;
  const issues = preview?.matches.filter((m) => m.problem).length ?? 0;
  const cut = designs.reduce((s, d) => s + d.cut, 0);
  return <ShopDialog title={revision ? 'Revise order' : 'Import order'} onClose={onClose}>
    <div class="shop-body">
      <p>Choose a CSV or paste two columns from your spreadsheet. Include every design{designs.some((d) => d.board !== undefined) ? ' across all boards' : ''} once.
        {cut ? <strong> Enter the new totals including the {cut} already cut.</strong> : ' Use whole quantities of at least one.'}</p>
      <div class="order-inputs">
        <input ref={input} type="file" accept=".csv,.tsv,.txt" aria-label="Order file" onClick={(e) => { e.currentTarget.value = ''; }} onChange={(e) => {
          const picked = e.currentTarget.files?.[0];
          if (picked) read(picked);
        }} />
        <button type="button" class="link" onClick={() => template(orderTemplate(designs))}>Download CSV template</button>
      </div>
      <label class="order-paste">Paste order
        <textarea ref={editor} rows={4} value={text} wrap="off" spellcheck={false} placeholder={'filename,quantity\nplate.dxf,4\nbracket.dxf,8'}
          onInput={(e) => {
            version.current++; setReading(false); setFailure(''); input.current!.value = '';
            const value = e.currentTarget.value;
            if (value.length > ORDER_LIMIT) { setText(''); setFailure('Use an order of at most 2 MB.'); }
            else setText(value);
          }} />
      </label>
      <p class="hint">Use the template for part IDs and current quantities. Select a row number to edit that line.</p>
      {failure ? <p class="error" role="alert">{failure}</p> : null}
      {preview?.problems.map((problem) => <p class="error" role="alert">{problem}</p>)}
      {preview?.unread.length ? <p class="hint">Columns not read: <span {...NAME}>{short(preview.unread)}</span>.</p> : null}
      {verify ? <div class="order-verification">
        <strong>Check the drawings and any pieces already cut before replacing this order.</strong>
        <ul>{preview.drawingsToCheck.map((notice) => <li>{notice}</li>)}</ul>
        <label class="check"><input type="checkbox" checked={confirmed} onChange={(e) => setConfirmed(e.currentTarget.checked)} />
          I checked these changes.</label>
      </div> : null}
      {preview?.matches.length ? <Matches matches={preview.matches} revision={revision} onEdit={edit} /> : null}
    </div>
    <div class="shop-actions">
      <div role="status">{reading ? 'Reading order…' : preview?.order
        ? <><strong>{preview.total} ordered · {preview.total - cut} to cut</strong>
          <small>{preview.order.length} {preview.order.length === 1 ? 'design' : 'designs'} matched · {preview.changes} {preview.changes === 1 ? 'change' : 'changes'}</small></>
        : issues ? `Check ${issues} ${issues === 1 ? 'row' : 'rows'}. No quantities changed.` : 'Review the matches before applying.'}</div>
      <button type="button" onClick={onClose}>Cancel</button>
      <button type="button" class="primary" disabled={!preview?.order || reading || !!failure || (!!verify && !confirmed)}
        onClick={() => preview?.order && onApply(preview.order)}>Apply order</button>
    </div>
  </ShopDialog>;
}

export function Counts({ review }: { review: OrderReview }) {
  const { rows, ordered, planned, cut, toCut, unplaced } = review;
  return <div class="order-table" role="region" tabIndex={0} aria-label="Counts by design">
    <table><thead><tr><th>Design</th><th>Order</th><th>Entered</th><th>Cut</th><th>To cut</th><th>On new sheets</th><th>Unplaced</th></tr></thead>
      <tbody>{rows.map((r) => <tr class={r.problem ? 'order-issue' : ''}>
        <td><Drawing {...r} />{r.problem ? <strong>{r.problem}</strong> : null}</td>
        <td data-label="Order">{r.ordered}</td><td data-label="Entered">{r.design?.current ?? '–'}</td>
        <td data-label="Cut">{r.cut}</td><td data-label="To cut">{r.toCut}</td>
        <td data-label="On new sheets">{r.planned}</td><td data-label="Unplaced">{r.unplaced}</td>
      </tr>)}</tbody>
      <tfoot><tr><th>Total</th><td data-label="Order">{ordered}</td><td data-label="Entered">{rows.reduce((n, r) => n + (r.design?.current ?? 0), 0)}</td>
        <td data-label="Cut">{cut}</td><td data-label="To cut">{toCut}</td>
        <td data-label="On new sheets">{planned}</td><td data-label="Unplaced">{unplaced}</td></tr></tfoot>
    </table>
  </div>;
}

export function OrderDifferences({ review, onRestore, onReview }: {
  review: OrderReview; onRestore: () => void; onReview: () => void;
}) {
  return <section class="order-errors" aria-label="Order differences">
    <strong>Check the order before nesting or cutting</strong>
    <ul>{review.issues.slice(0, 5).map((r) => <li>
      <span><Drawing {...r} /></span><strong>{r.problem}</strong>
    </li>)}</ul>
    <p class="hint">Project ZIP will save the job without cutting files.</p>
    <div class="order-start">
      {review.canRestore ? <button onClick={onRestore}>Restore order quantities</button> : null}
      <button class="link" onClick={onReview}>{review.rows.length === 1 ? 'Check this design' : `Check all ${review.rows.length} designs`}</button>
    </div>
  </section>;
}

export function OrderCheck({ review, onClose, onRestore, onRevise, onUnlink, onCounts }: {
  review: OrderReview; onClose: () => void; onRestore: () => void; onRevise: () => void; onUnlink: () => void; onCounts: () => void;
}) {
  const [confirm, setConfirm] = useState(false);
  return <ShopDialog title="Order check" onClose={onClose}>
    <div class="shop-body">
      {review.issues.length
        ? <p class="error">Check the highlighted designs. Correct the quantities or revise the order before nesting or downloading cutting files.</p>
        : <p><strong>{review.rows.length === 1 ? 'The design matches' : `All ${review.rows.length} designs match`} the order.</strong>{' '}
          {review.toCut} still to cut. {review.unplaced} unplaced.</p>}
      <Counts review={review} />
      <p class="hint">To cut includes copies on new sheets and those still unplaced. Only checked layouts count toward new sheets.</p>
    </div>
    <div class="shop-actions">{confirm ? <>
      <div>Keep these quantities and stop checking against the order?</div>
      <button onClick={() => setConfirm(false)}>Keep checking</button>
      <button onClick={onUnlink}>Confirm unlink</button>
    </> : <>
      <button type="button" class="link" onClick={() => setConfirm(true)}>Unlink order</button>
      <div class="spacer" />
      <button onClick={onCounts}>Counts CSV</button>
      <button onClick={onRevise}>Revise order</button>
      {review.canRestore ? <button class="primary" onClick={onRestore}>Restore order quantities</button> : null}
    </>}</div>
  </ShopDialog>;
}
