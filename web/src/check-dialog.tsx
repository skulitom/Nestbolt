import { useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import type { ArchiveReport } from './check-archive';
import { DrawingWarnings } from './cutting-dialog';
import { cuttingFiles } from './cutting-list';
import { drawingChecks } from './drawing-checks';
import { checkArchive } from './engine';
import { designsFor, projectBoards, reviewOrder } from './order';
import { ShopDialog } from './order-dialog';
import type { Project } from './types';

function Differences({ title, files }: { title: string; files: string[] }) {
  if (!files.length) return null;
  const list = (names: string[]) => <ul>{names.map(name => <li key={name}>{name}</li>)}</ul>;
  return <div class="zip-files">
    <strong>{title} ({files.length})</strong>
    {list(files.slice(0, 6))}
    {files.length > 6 ? <details><summary>Show {files.length - 6} more</summary>{list(files.slice(6))}</details> : null}
  </div>;
}

function Comparison({ report }: { report: ArchiveReport }) {
  const { matched, missing, changed, extra } = report;
  if (!missing.length && !changed.length && !extra.length)
    return <div class="zip-match" role="status">
      <strong>{matched === 1 ? 'The file matches' : `All ${matched} files match`} the current export.</strong>
      <p>Check the outlines and machine settings in your cutting software before cutting.</p>
    </div>;
  return <div class="zip-differences" role="alert">
    <strong>This ZIP differs from the current export.</strong>
    <p>Check the revision, sheet settings and sheets already cut. Download the sheets again if the open job is correct.</p>
    <div class="zip-groups">
      <Differences title="Missing from this ZIP" files={missing} />
      <Differences title="Different contents" files={changed} />
      <Differences title="Extra in this ZIP" files={extra} />
    </div>
  </div>;
}

/** A check belongs to this open dialog and its snapshot of the job. Closing
 * it also stops the worker so a result can't follow the operator into an edit. */
export function CheckDialog({ job, allowPartial, onClose }: { job: Project; allowPartial: boolean; onClose: () => void }) {
  const input = useRef<HTMLInputElement>(null);
  const current = useRef<AbortController>();
  const [name, setName] = useState('');
  const [report, setReport] = useState<ArchiveReport>();
  const [error, setError] = useState('');
  const pending = !!name && !report && !error;
  const { planned, cut, unplaced } = useMemo(() => reviewOrder(designsFor(projectBoards(job)), job.order), [job]);
  const sheets = useMemo(() => cuttingFiles(job).reduce((sum, b) => sum + b.sheets.length, 0), [job]);
  const checks = useMemo(() => drawingChecks(job), [job]);
  useLayoutEffect(() => () => current.current?.abort(), []);

  async function compare(files: FileList | null) {
    if (!files?.length) return;
    current.current?.abort();
    const controller = current.current = new AbortController();
    setReport(undefined);
    const file = files[0];
    setName(file.name);
    if (files.length !== 1) { setError('Choose one sheets ZIP at a time.'); return; }
    setError('');
    try {
      const result = await checkArchive(job, file, allowPartial, controller.signal);
      if (!controller.signal.aborted) setReport(result);
    } catch (e) {
      if (!controller.signal.aborted) setError(e instanceof Error ? e.message : String(e));
    }
  }

  return <ShopDialog title="Check sheets ZIP" onClose={onClose}>
    <div class="shop-body zip-check" onDragOver={e => e.preventDefault()}
      onDrop={e => { e.preventDefault(); void compare(e.dataTransfer?.files ?? null); }}>
      <div>
        <strong>{job.name}</strong>
        <p>{planned} {planned === 1 ? 'piece' : 'pieces'} on {sheets} new {sheets === 1 ? 'sheet' : 'sheets'} · {cut} already cut</p>
        {unplaced ? <p class="cut-alert">Partial job. {unplaced} unplaced.</p> : null}
      </div>
      <p>Choose the original sheets ZIP from this computer or a USB drive. Nestbolt compares each file with a fresh export offline. Both copies stay unchanged.</p>
      <div class="zip-pick">
        <input hidden type="file" ref={input} accept=".zip,application/zip" aria-label="Sheets ZIP"
          onClick={e => { e.currentTarget.value = ''; }} onChange={e => void compare(e.currentTarget.files)} />
        <button type="button" onClick={() => input.current?.click()}>Choose sheets ZIP</button>
        <span>{name || 'or drop it here'}</span>
      </div>
      {pending ? <p role="status">Checking files…</p> : null}
      {error ? <p class="error" role="alert">Could not check this ZIP. {error}</p> : null}
      {report ? <Comparison report={report} /> : null}
      <DrawingWarnings checks={checks} />
    </div>
    <div class="shop-actions">
      <small>Check again after editing or marking a sheet cut.</small>
      <button type="button" onClick={onClose}>{pending ? 'Cancel check' : 'Done'}</button>
    </div>
  </ShopDialog>;
}
