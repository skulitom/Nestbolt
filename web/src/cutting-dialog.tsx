import { Fragment } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { CuttingList, SheetPart } from './cutting-list';
import { drawingAdvice, type DrawingChecks } from './drawing-checks';
import { partSize } from './fit';
import { ShopDialog } from './order-dialog';
import type { OrderReview } from './order';
import { PartThumb } from './preview';
import { PositionDetail, Positions } from './sheet-positions';
import { partGeometry } from './types';
import type { Unit } from './units';
import { lengthText } from './units';
import './cutting-list.css';
import { NAME } from './language';

export interface ListView {
  list: CuttingList;
  review: OrderReview;
}

interface Props extends ListView {
  name: string;
  checks: DrawingChecks;
  linked: boolean;
  unit: Unit;
  onClose: () => void;
  onCsv: () => void;
  onCounts: () => void;
}

const size = (width: number, height: number, unit: Unit) =>
  [width, height].map((mm) => Number(lengthText(mm, unit, 2))).join(' × ') + ' ' + unit;

/** A modal dialog is fixed on the screen. Print its content in normal page flow, with a repeating sheet heading. */
function usePaperCopy() {
  const content = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    let paper: HTMLElement | undefined;
    const clear = () => {
      document.documentElement.classList.remove('printing-cuts');
      paper?.remove(); paper = undefined;
    };
    const prepare = () => {
      clear();
      if (!content.current) return;
      paper = content.current.cloneNode(true) as HTMLElement;
      paper.classList.add('cut-paper');
      for (const more of paper.querySelectorAll<HTMLDetailsElement>('.drawing-checks details')) more.open = true;
      // The source dialog stays mounted, but is hidden in print. Resolve
      // each map's shapes within the visible copy and keep IDs unique.
      for (const path of paper.querySelectorAll('.position-map defs path')) path.id += '-paper';
      for (const use of paper.querySelectorAll('.position-map use')) use.setAttribute('href', use.getAttribute('href') + '-paper');
      document.body.appendChild(paper);
      document.documentElement.classList.add('printing-cuts');
    };
    window.addEventListener('beforeprint', prepare);
    window.addEventListener('afterprint', clear);
    return () => {
      window.removeEventListener('beforeprint', prepare);
      window.removeEventListener('afterprint', clear);
      clear();
    };
  }, []);
  return content;
}

export function DrawingWarnings({ checks, compact, summary }: { checks: DrawingChecks; compact?: boolean; summary?: string }) {
  if (!checks.size) return null;
  const entries = [...checks].map(([file, reasons]) => <li key={file}>
    <strong {...NAME}>{file}</strong> — {reasons.slice(0, 4).join(' ')}
    {reasons.length > 4 ? <details><summary>Show {reasons.length - 4} more warnings</summary>
      {reasons.slice(4).join(' ')}</details> : null}
  </li>);
  const body = <>
    <ul>{entries.slice(0, 4)}</ul>
    {entries.length > 4 ? <details><summary>Show {entries.length - 4} more drawings</summary><ul>{entries.slice(4)}</ul></details> : null}
    <p>{drawingAdvice}</p>
  </>;
  const files = [...checks.keys()].slice(0, 2).join(', ') + (checks.size > 2 ? ` and ${checks.size - 2} more` : '');
  return <div class="left-out drawing-checks" role="group" aria-label="Drawings to check">
    {compact ? <details>
      <summary><strong>Check for missing cuts</strong> · {files}</summary>
      {summary ? <p>{summary}</p> : null}
      {body}
    </details> : <>
      <p><strong>Check {checks.size === 1 ? 'one drawing' : `${checks.size} drawings`} before cutting.</strong></p>
      {body}
    </>}
  </div>;
}

export function CuttingDialog({ name, checks, linked, unit, list, review, onClose, onCsv, onCounts }: Props) {
  const content = usePaperCopy();
  const [counted, setCounted] = useState(0);
  const [maps, setMaps] = useState(false);
  const [detail, setDetail] = useState<SheetPart>();
  const mapButton = useRef<HTMLButtonElement>(null);
  const hideMap = () => { setDetail(undefined); mapButton.current?.focus(); };
  const { ordered, planned, cut, unplaced } = review;
  const partial = unplaced > 0;
  return <ShopDialog title="Cutting list" onClose={onClose}>
    <div class="shop-body">
      <div ref={content} class="cut-job">
        <div class="cut-heading">
          <h3 {...NAME}>{name}</h3>
          <span>{linked ? 'Checked against order' : 'Manual quantities'}</span>
          <p>{ordered} {linked ? 'ordered' : 'requested'} · {cut} already cut · <strong>{planned} on {list.length} new {list.length === 1 ? 'sheet' : 'sheets'}</strong></p>
          {partial ? <p class="cut-alert">Partial job. {unplaced} unplaced. See the outstanding quantities below.</p> : null}
          {list.length ? <p class="hint">Use one file per sheet. Tick each design after counting the pieces. Already-cut sheets are excluded.</p>
            : <p>No new sheets to cut.</p>}
          {list.length ? <p class="cut-progress" role="status"><strong>{counted} of {planned} {planned === 1 ? 'piece' : 'pieces'} counted.</strong>{' '}
            Ticks clear when you close this list. Use <strong>Already cut</strong> in Result to record a sheet.</p> : null}
          {planned ? <div class="position-choice">
            <label class="check"><input type="checkbox" checked={maps} onChange={e => {
              setMaps(e.currentTarget.checked); setDetail(undefined);
            }} /> Show sheet positions</label>
            <small>{maps ? 'Select a map to see the surrounding parts. Visible maps print with the list.' : 'Find each design on the sheet.'}</small>
          </div> : null}
        </div>
        <DrawingWarnings checks={checks} />
        {list.map((s, i) => <table class="cut-sheet" aria-label={`${s.board ?? name} ${s.id}`}>
          <thead>
            <tr><th colSpan={4}>
              <div class="cut-label">
                <div><span class="paper-job"><span {...NAME}>{name}</span> · {partial ? 'Partial job · ' : ''}</span>
                  {s.board !== undefined ? `${s.board} · ` : ''}{s.id} · {size(s.stock.width_mm, s.stock.height_mm, unit)}
                  {s.stock.outline_mm?.length ? ' · remnant' : ''}</div>
                <span>{i + 1} / {list.length} · {s.count} {s.count === 1 ? 'piece' : 'pieces'}</span>
              </div>
              <small>{s.files.filter((f) => f !== s.editable).map((f) => f.name).join(' or ')}</small>
              {s.editable ? <small>Keep {s.editable.name} for editing. It uses the original starts.</small> : null}
              {s.stock.from_import ? <small>Stock from {s.stock.from_import}</small> : null}
              {s.leads ? <small>Review LEADIN and turn off its layer output before cutting.
                {s.leadFlags ? <strong> {s.leadFlags} {s.leadFlags === 1 ? 'flag needs' : 'flags need'} manual attention.</strong> : null}</small> : null}
              {s.common ? <small>Shared cuts can join the outlines of several parts.</small> : null}
            </th></tr>
            <tr><th>{maps ? <span class="position-head">Position</span> : null}Design</th><th>Part size</th><th>Qty</th><th>Counted</th></tr>
          </thead>
          <tbody>{s.parts.map(row => {
            const { design: d, count, mirrored } = row;
            const location = `${count} of ${d.id} on ${s.board ? s.board + ' ' : ''}${s.id}`;
            return <Fragment key={d.key}>
              <tr>
                <td><div class="cut-design">
                  {maps ? <button type="button" class="position-button" aria-label={`Locate ${location}`}
                    aria-expanded={detail === row} onClick={e => {
                      mapButton.current = e.currentTarget;
                      setDetail(detail === row ? undefined : row);
                    }}>
                    <Positions sheet={s} row={row} />
                  </button> : null}
                  <PartThumb polygons={partGeometry(d.part!)} color="currentColor" part={d.part} />
                  <div {...NAME}>{d.file || d.id}<small {...NAME}>{d.id}{d.part?.label ? ` · ${d.part.label}` : ''}</small>
                    {checks.has(d.file) ? <strong class="cut-alert">Check drawing</strong> : null}
                    {mirrored ? <small>Includes {mirrored} mirrored</small> : null}
                  </div>
                </div></td>
                <td>{size(...partSize(d.part!), unit)}</td>
                <td><strong>{count}</strong></td>
                <td><input type="checkbox" class="cut-box" aria-label={`Counted ${location}`}
                  onChange={(e) => { const delta = e.currentTarget.checked ? count : -count; setCounted((n) => n + delta); }} /></td>
              </tr>
              {detail === row ? <PositionDetail sheet={s} row={row} close={hideMap} /> : null}
            </Fragment>;
          })}</tbody>
        </table>)}
        {partial ? <div class="cut-short">
          <h3>Still unplaced · {unplaced}</h3>
          <p>These copies have no cutting files in this batch.</p>
          <ul>{review.rows.filter((r) => r.unplaced).map((r) =>
            <li>{r.board !== undefined ? `${r.board} · ` : ''}{r.file} ({r.id}) × {r.unplaced}</li>)}</ul>
        </div> : null}
      </div>
    </div>
    <div class="shop-actions">
      <button type="button" onClick={onCounts}>Counts CSV</button>
      <button type="button" onClick={onCsv} disabled={!list.length}>Cutting list CSV</button>
      <div class="spacer" />
      <button type="button" class="primary" onClick={() => window.print()}>Print cutting list</button>
    </div>
  </ShopDialog>;
}
